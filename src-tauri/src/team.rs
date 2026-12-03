//! 팀 저장소 창구 — GitHub 로그인(device flow·키체인 토큰)·팀 변경 받기·내 수정 보내기를 보관함마다 묶는다
//! (Electron 판 `ipc/github-handlers.ts`·`ipc/sync-handlers.ts`). 받기는 보관함마다 한 번에 하나 — 겹쳐 부르면 진행 중인
//! 받기가 끝나길 기다렸다 그 결과를 돌려준다. 긴 git(가져오기 10분)은 명령이 blocking 스레드로 넘긴다.
//! ui-hangul-ignore: 개발자 주석

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, TryLockError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use doki_git::{Git, GithubUser};
use doki_github::share::{LiveShareDeps, share_edits};
use doki_github::sync::{
    CommitBlocked, ReceiveOpts, commit_new_docs, counts, look_for_team_changes, receive,
    unpushed_count, unpushed_files,
};
use doki_github::{
    DeviceAuth, Endpoints, MemoryStore, ShareFailure, Shared, SyncFailure, SyncSkip, SyncState,
    TokenStore, Visibility,
};
use doki_vault::{VaultKind, vault_kind_of};
use serde::Serialize;

/// 보관함 하나의 받기 자리 — 마지막 상태와 한 번에 하나만 도는 받기
#[derive(Default)]
struct SyncSlot {
    state: Mutex<SyncState>,
    run: Mutex<()>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 앱에 하나 — 로그인과 보관함마다의 받기 상태
pub struct TeamDesk {
    pub auth: Arc<DeviceAuth>,
    pub visibility: Visibility,
    slots: Mutex<HashMap<PathBuf, Arc<SyncSlot>>>,
    sharing: AtomicBool,
    last_look: Mutex<HashMap<PathBuf, Instant>>,
    /// 로그인한 GitHub 아이디(`<앱 데이터>/github-user.json`) — 커밋 작성자가 된다
    user_file: PathBuf,
}

/// 창을 오가며 켤 때마다 가져오지 않게 — 이보다 짧은 사이에는 다시 보지 않는다(보관함마다)
const LOOK_GAP: Duration = Duration::from_secs(15);

impl TeamDesk {
    pub fn new(endpoints: Endpoints, store: Arc<dyn TokenStore>, data_dir: &Path) -> Self {
        Self {
            visibility: Visibility::new(endpoints.clone()),
            auth: Arc::new(DeviceAuth::new(endpoints, store)),
            slots: Mutex::new(HashMap::new()),
            sharing: AtomicBool::new(false),
            last_look: Mutex::new(HashMap::new()),
            user_file: data_dir.join("github-user.json"),
        }
    }

    /// 시험·처음 — 메모리 보관, 실행 환경의 GitHub 주소
    pub fn in_memory(data_dir: &Path) -> Self {
        Self::new(
            Endpoints::from_env(),
            Arc::new(MemoryStore::default()),
            data_dir,
        )
    }

    fn slot(&self, vault: &Path) -> Arc<SyncSlot> {
        Arc::clone(lock(&self.slots).entry(vault.to_path_buf()).or_default())
    }

    pub fn signed_in(&self) -> bool {
        self.auth.token().is_some()
    }

    pub fn saved_user(&self) -> Option<GithubUser> {
        let raw: serde_json::Value =
            serde_json::from_slice(&fs::read(&self.user_file).ok()?).ok()?;
        doki_github::parse_github_user(&raw)
    }

    pub fn save_user(&self, user: Option<&GithubUser>) {
        let result = match user {
            None => match fs::remove_file(&self.user_file) {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
                _ => Ok(()),
            },
            Some(user) => fs::create_dir_all(self.user_file.parent().unwrap_or(Path::new(".")))
                .and_then(|()| {
                    fs::write(
                        &self.user_file,
                        serde_json::json!({ "login": user.login, "id": user.id }).to_string(),
                    )
                }),
        };
        if let Err(err) = result {
            crate::doki_warn!("could not remember the GitHub account: {err}");
        }
    }

    /// 보관함을 바꾸면 그 보관함의 이전 결과는 남기지 않는다
    pub fn reset(&self, vault: &Path) {
        *lock(&self.slot(vault).state) = SyncState::default();
    }

    /// 고르기를 하나 끝냈다 — 남은 목록만 바꾼다
    pub fn set_conflicts(&self, vault: &Path, remaining: Vec<String>) {
        lock(&self.slot(vault).state).conflicts = remaining;
    }

    /// 방금 살펴봤으면 true — 살펴볼 차례면 시각을 적고 false
    pub fn looked_recently(&self, vault: &Path) -> bool {
        let mut looks = lock(&self.last_look);
        if looks.get(vault).is_some_and(|at| at.elapsed() < LOOK_GAP) {
            return true;
        }
        looks.insert(vault.to_path_buf(), Instant::now());
        false
    }
}

/// 받기 한 번에 필요한 것 — 앱 상태를 빌리지 않고 blocking 스레드로 넘긴다
pub struct SyncCtx {
    pub git: Arc<Git>,
    pub git_lock: Arc<Mutex<()>>,
    pub busy: Arc<dyn Fn(&Path) -> bool + Send + Sync>,
    pub team: Arc<TeamDesk>,
    pub vault: PathBuf,
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_millis() as f64)
}

fn full_vault(vault: &Path) -> bool {
    vault_kind_of(vault) == Some(VaultKind::Full)
}

impl SyncCtx {
    /// 수만 다시 센다 — 마지막 받기 결과 위에
    pub fn recount(&self) -> SyncState {
        let slot = self.team.slot(&self.vault);
        let has_remote = doki_github::remote::read_remote(&self.git, &self.vault).is_some();
        let fresh = counts(&self.git, &self.vault);
        let on_work_branch = self
            .git
            .run(&self.vault, &["branch", "--show-current"])
            .map_or(true, |b| doki_vault::is_work_branch(b.trim()));
        let mut state = lock(&slot.state);
        *state = state
            .clone()
            .with_counts(fresh, has_remote)
            .with_branch(on_work_branch);
        state.clone()
    }

    fn set(&self, next: SyncState) -> SyncState {
        let slot = self.team.slot(&self.vault);
        *lock(&slot.state) = next.clone();
        next
    }

    /// 팀 변경 받기 — 진행 중인 받기가 있으면 그것이 끝나길 기다려 그 결과를 돌려준다.
    /// `on_running` 은 받기를 시작할 때 화면에 "받는 중" 을 알린다
    pub fn sync(
        &self,
        fetch_timeout: Option<Duration>,
        on_running: &dyn Fn(&SyncState),
    ) -> SyncState {
        // 읽기 중심 폴더에는 팀 저장소가 없다 — 조용히 건너뛴다
        if !full_vault(&self.vault) {
            return lock(&self.team.slot(&self.vault).state).clone();
        }
        let slot = self.team.slot(&self.vault);
        let _run = match slot.run.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::WouldBlock) => {
                drop(lock(&slot.run));
                return self.recount();
            }
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
        };
        let running = {
            let mut state = lock(&slot.state);
            state.running = true;
            state.error = None;
            state.clone()
        };
        on_running(&running);
        let outcome = {
            let _git = lock(&self.git_lock);
            receive(
                &self.git,
                &self.vault,
                ReceiveOpts {
                    signed_in: self.team.signed_in(),
                    fetch_timeout,
                },
                &|| (self.busy)(&self.vault),
            )
        };
        let current = lock(&slot.state).clone();
        self.set(current.with_received(outcome, now_ms()));
        self.recount()
    }

    /// 팀에 새 변경이 있는지만 본다 — 합치지 않는다. 받는 중·방금 본 뒤면 건너뛴다
    pub fn look(&self) -> Option<SyncState> {
        if !full_vault(&self.vault) || self.team.looked_recently(&self.vault) {
            return None;
        }
        let slot = self.team.slot(&self.vault);
        let _run = slot.run.try_lock().ok()?;
        {
            let _git = lock(&self.git_lock);
            look_for_team_changes(&self.git, &self.vault);
        }
        Some(self.recount())
    }

    /// 안 올린 내 수정을 팀 확인 요청(PR)으로 — 먼저 받고, 고른 새 문서를 저장한 뒤 보낸다
    pub fn share(
        &self,
        include: &[String],
        on_running: &dyn Fn(&SyncState),
    ) -> Result<Shared, ShareRefusal> {
        if !full_vault(&self.vault) {
            return Err(ShareRefusal::ReadOnlyFolder);
        }
        if self.team.sharing.swap(true, Ordering::SeqCst) {
            return Err(ShareRefusal::Sending);
        }
        struct Release<'a>(&'a AtomicBool);
        impl Drop for Release<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }
        let _release = Release(&self.team.sharing);
        let state = self.sync(None, on_running);
        if let Some(reason) = state.error {
            return Err(ShareRefusal::Sync { reason });
        }
        if !state.conflicts.is_empty() {
            return Err(ShareRefusal::Conflict);
        }
        if state.held.is_some() || state.skipped == Some(SyncSkip::ReviewPending) {
            return Err(ShareRefusal::DraftWaiting);
        }
        match state.skipped {
            Some(SyncSkip::Busy) => return Err(ShareRefusal::IngestRunning),
            Some(SyncSkip::SignedOut) => return Err(ShareRefusal::LoginNeeded),
            Some(SyncSkip::NoRemote) => return Err(ShareRefusal::NotLinked),
            Some(_) => return Err(ShareRefusal::PullBeforeSend),
            None => {}
        }
        // 고른 새 문서는 받은 뒤에 저장한다 — 팀 최신 위에 얹혀야 요청이 깨끗하다
        if !include.is_empty() {
            let committed = {
                let _git = lock(&self.git_lock);
                commit_new_docs(&self.git, &self.vault, include)
            };
            match committed {
                Ok(None) => {}
                Ok(Some(blocked)) => return Err(ShareRefusal::Blocked { blocked }),
                Err(err) => {
                    return Err(ShareRefusal::Sync {
                        reason: SyncFailure::Failed {
                            detail: err.to_string(),
                        },
                    });
                }
            }
        }
        if unpushed_count(&self.git, &self.vault) == 0 {
            return Err(ShareRefusal::NothingToSend);
        }
        let files = unpushed_files(&self.git, &self.vault);
        let deps = LiveShareDeps {
            git: &self.git,
            vault: &self.vault,
            endpoints: self.team.auth.endpoints(),
            token: self.team.auth.token(),
            visibility: &self.team.visibility,
        };
        share_edits(&self.git, &self.vault, &files, &deps)
            .map_err(|reason| ShareRefusal::Share { reason })
    }
}

/// 내 수정을 보내지 못한 이유 — 문장은 렌더러 사전(`syncMain.*`·`reviewMain.*`)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ShareRefusal {
    NoVault,
    ReadOnlyFolder,
    Sending,
    Conflict,
    DraftWaiting,
    IngestRunning,
    LoginNeeded,
    NotLinked,
    PullBeforeSend,
    NothingToSend,
    Blocked { blocked: CommitBlocked },
    Sync { reason: SyncFailure },
    Share { reason: ShareFailure },
}
