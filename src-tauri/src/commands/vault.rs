//! 보관함 열기·파일 트리·문서 읽기/저장 명령 — Electron 판 `vault-handlers.ts`(상태·열기·최근)와 `wiki-handlers.ts`(트리·읽기·저장·잠금).
//! 로직은 doki-vault, 여기는 상태·설정 연결과 오류 코드만. 무거운 일은 `async` 명령으로 main 스레드 밖에서. ui-hangul-ignore: 주석

use std::path::{Path, PathBuf};

use doki_git::Git;
use doki_github::user::fetch_github_user;
use doki_github::{
    CloneFailure, Generated, PushFailure, RepoFailure, RepoWhy, STARTER_NAME_TRIES, STARTER_REPO,
    VAULT_TEMPLATE, clone_vault_into, create_team_repo, generate_from_template, is_full_name,
    starter_repo_name,
};
use doki_vault::{
    AdoptPreview, Adopted, DocHistory, DocKind, DocText, EditLock, SetupFailure, TreeEntry,
    VaultKind, WriteError, WriteRefusal,
};
use serde::Serialize;
use specta::Type;
use tauri::State;

use crate::error::{CommandError, ErrorCode};
use crate::events;
use crate::state::AppState;

/// 열기 실패 사유 — 문구는 화면이 사전으로 만든다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case", tag = "code")]
pub enum VaultOpenError {
    /// 폴더가 아니거나 없다 — 빠진 항목과 고른 폴더
    NotVault { dir: String, missing: Vec<String> },
    /// 최근 목록에 없는 폴더
    NotRecent,
    /// 폴더 값이 비었거나 이상하다
    NoVaultDir,
    /// 만들기·보관함으로 쓰기가 안 됐다 — 그 폴더와 이유
    SetupFailed { dir: String, reason: SetupFailure },
    /// 보관함으로 쓸 폴더(뼈대 없는 열린 폴더)가 없다
    PickAdoptFirst,
    /// 첫 실행 보관함을 둘 곳을 만들지 못했다
    ParentFailed { path: String },
    /// 팀 보관함 주소가 GitHub 저장소 주소가 아니다
    NotRepoUrl,
    /// GitHub 로그인 없이는 팀 보관함을 받을 수 없다
    NeedLogin,
    /// 받은 초대를 수락하지 못했다
    Invite { failure: RepoFailure },
    /// 첫 실행 GitHub 길 — 로그인한 아이디를 확인하지 못했다(로그인 풀림·오프라인). 아무것도 만들지 않았다
    LoginUnchecked,
    /// 첫 실행 GitHub 길 — 템플릿으로 내 저장소를 만들지 못했다
    Starter { failure: RepoFailure },
    /// 팀 보관함을 받지 못했다
    Clone { reason: CloneFailure },
}

/// 첫 실행 보관함을 어디에 만들었나 — template = 내 GitHub 에 템플릿으로, skeleton = 앱 뼈대 + 내 GitHub, local = 이 컴퓨터에만
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum StarterVia {
    Local,
    Template,
    Skeleton,
}

/// 보관함은 만들었지만 GitHub 에 올리지 못했다 — 저장소를 못 만들었거나(repo) 잇고 올리지 못했다(push)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum StarterPublishError {
    Repo { failure: RepoFailure },
    Push { reason: PushFailure },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Starter {
    pub via: StarterVia,
    /// 내 GitHub 저장소(`owner/name`) — 만들지 못했으면 없다
    #[serde(skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub repo: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub publish_error: Option<StarterPublishError>,
}

/// `AppApi.getVaultStatus` 모양 — 열기 실패는 `error` 에 사유 종류로
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct VaultStatus {
    pub vault_dir: Option<String>,
    pub valid: bool,
    pub missing: Vec<String>,
    pub kind: Option<VaultKind>,
    pub recent_vaults: Vec<String>,
    pub error: Option<VaultOpenError>,
    /// 방금 폴더를 보관함으로 삼았다 — 대기함에 넣은 노트 수와 그 사람 것이라 둔 파일
    pub adopted: Option<Adopted>,
    /// 방금 첫 실행 보관함을 만들었다
    pub starter: Option<Starter>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct SavedDoc {
    /// 저장한 글의 sha256 — 편집기의 다음 저장 기준
    pub hash: String,
}

pub(crate) fn status(state: &AppState) -> VaultStatus {
    let settings = {
        let _guard = state.settings_lock();
        state.settings().load()
    };
    let recent_vaults = settings.recent_vault_dirs();
    let Some(dir) = state.vault_dir().or_else(|| settings.vault_dir()) else {
        return VaultStatus {
            vault_dir: None,
            valid: false,
            missing: Vec::new(),
            kind: None,
            recent_vaults,
            error: None,
            adopted: None,
            starter: None,
        };
    };
    let vault_dir = Some(dir.to_string_lossy().into_owned());
    match doki_vault::open_vault(&dir) {
        Ok(kind) => VaultStatus {
            vault_dir,
            valid: true,
            missing: Vec::new(),
            kind: Some(kind),
            recent_vaults,
            error: None,
            adopted: None,
            starter: None,
        },
        Err(missing) => VaultStatus {
            vault_dir,
            valid: false,
            missing,
            kind: None,
            recent_vaults,
            error: None,
            adopted: None,
            starter: None,
        },
    }
}

pub(crate) fn with_error(state: &AppState, error: VaultOpenError) -> VaultStatus {
    VaultStatus {
        error: Some(error),
        ..status(state)
    }
}

/// 이 폴더를 열린 보관함으로 — 설정(마지막·최근)에 남기고 감시를 옮긴 뒤 탭들이 다시 읽게 알린다
pub(crate) fn switch_to(state: &AppState, dir: &Path) -> Result<VaultStatus, CommandError> {
    let dir = doki_settings::normalize_dir(dir);
    {
        let _guard = state.settings_lock();
        state
            .settings()
            .update(|s| s.open_vault_dir(&dir))
            .map_err(|err| CommandError::new(ErrorCode::SettingsWrite, err))?;
    }
    state.attach_vault(&dir);
    state.recover_notes(&dir);
    state.emit(events::WIKI_CHANGED, Vec::<String>::new());
    Ok(status(state))
}

/// 앱을 켤 때 — 마지막 보관함이 아직 폴더면 감시를 건다(설정은 그대로)
pub fn resume(state: &AppState) {
    resume_launched(state, None);
}

/// `launched` = 새 창으로 열기가 넘긴 보관함 — 있으면 그것을 열고 설정의 마지막 보관함은 덮지 않는다.
/// 실행 인자는 다른 프로그램도 줄 수 있다 — 표기를 하나로 맞추고 폴더 열기와 같은 판정(open_vault: 폴더면 뼈대·아무
/// 폴더 모두 연다)을 통과할 때만 쓰고, 아니면 설정의 마지막 보관함으로 돌아간다
pub fn resume_launched(state: &AppState, launched: Option<PathBuf>) {
    let launched = launched
        .map(|dir| doki_settings::normalize_dir(&dir))
        .filter(|dir| {
            let ok = doki_vault::open_vault(dir).is_ok();
            if !ok {
                crate::doki_warn!("ignored a launch folder that is not a vault");
            }
            ok
        });
    let dir = launched.or_else(|| {
        let _guard = state.settings_lock();
        state.settings().load().vault_dir()
    });
    if let Some(dir) = dir.filter(|d| d.is_dir()) {
        state.attach_vault(&dir);
        state.recover_notes(&dir);
    }
}

fn open_dir(state: &AppState) -> Result<PathBuf, CommandError> {
    state
        .vault_dir()
        .ok_or_else(|| CommandError::bare(ErrorCode::NoVault))
}

#[tauri::command(async)]
#[specta::specta]
pub fn vault_get_status(state: State<'_, AppState>) -> VaultStatus {
    status(&state)
}

/// 폴더를 골라 연다 — 뼈대 보관함이든 아무 폴더든 존재하는 폴더면 연다(아무 폴더는 읽기 중심).
/// 노트가 있는 아무 폴더를 보관함으로 삼는 길은 연 다음 `vault_adopt`
#[tauri::command(async)]
#[specta::specta]
pub fn vault_open(state: State<'_, AppState>) -> Result<VaultStatus, CommandError> {
    let Some(dir) = state.pick_folder() else {
        return Ok(status(&state));
    };
    match doki_vault::open_vault(&dir) {
        Ok(_) => switch_to(&state, &dir),
        Err(missing) => Ok(with_error(
            &state,
            VaultOpenError::NotVault {
                dir: dir.to_string_lossy().into_owned(),
                missing,
            },
        )),
    }
}

/// 최근 보관함으로 — 경로는 목록 안의 것만 받는다
#[tauri::command(async)]
#[specta::specta]
pub fn vault_open_recent(
    state: State<'_, AppState>,
    dir: String,
) -> Result<VaultStatus, CommandError> {
    if dir.is_empty() || dir.len() > 4096 {
        return Ok(with_error(&state, VaultOpenError::NoVaultDir));
    }
    let wanted = doki_settings::normalize_vault_key(Path::new(&dir));
    let recents = {
        let _guard = state.settings_lock();
        state.settings().load().recent_vault_dirs()
    };
    // 목록에 적힌 그 폴더를 연다 — 입력은 고를 때만 쓴다
    let Some(entry) = recents
        .iter()
        .find(|entry| doki_settings::normalize_vault_key(Path::new(entry)) == wanted)
    else {
        return Ok(with_error(&state, VaultOpenError::NotRecent));
    };
    let dir = PathBuf::from(entry);
    match doki_vault::open_vault(&dir) {
        Ok(_) => switch_to(&state, &dir),
        Err(missing) => Ok(with_error(
            &state,
            VaultOpenError::NotVault {
                dir: dir.to_string_lossy().into_owned(),
                missing,
            },
        )),
    }
}

#[tauri::command(async)]
#[specta::specta]
pub fn vault_list_tree(state: State<'_, AppState>) -> Result<Vec<TreeEntry>, CommandError> {
    let dir = open_dir(&state)?;
    doki_vault::vault_tree(&dir).map_err(|err| {
        // 원문(경로·시스템 코드)은 detail 로만 — 화면에는 할 일을 말한다
        CommandError::new(ErrorCode::TreeFailed, err)
    })
}

#[tauri::command(async)]
#[specta::specta]
pub fn wiki_read_page(state: State<'_, AppState>, rel: String) -> Result<DocText, CommandError> {
    if rel.is_empty() {
        return Err(CommandError::bare(ErrorCode::BadPath));
    }
    let dir = open_dir(&state)?;
    doki_vault::read_doc(&dir, &rel).ok_or_else(|| CommandError::bare(ErrorCode::PageUnreadable))
}

fn refusal(refusal: WriteRefusal) -> CommandError {
    let (code, detail) = match refusal {
        WriteRefusal::BadPath => (ErrorCode::BadPath, ""),
        WriteRefusal::MdOnly => (ErrorCode::MdOnly, ""),
        WriteRefusal::TextOnly => (ErrorCode::TextOnly, ""),
        WriteRefusal::Locked(lock) => (ErrorCode::EditLocked, lock_name(lock)),
        WriteRefusal::IngestBusy => (ErrorCode::IngestBusy, ""),
        WriteRefusal::NoDefaultBranch => (ErrorCode::NoDefaultBranch, ""),
        WriteRefusal::DraftPending => (ErrorCode::DraftPending, ""),
        WriteRefusal::TeamPending => (ErrorCode::TeamPending, ""),
        WriteRefusal::ConflictPending => (ErrorCode::ConflictPending, ""),
        WriteRefusal::MidMerge => (ErrorCode::MidMerge, ""),
        WriteRefusal::FileGone => (ErrorCode::FileGone, ""),
        WriteRefusal::FileChanged => (ErrorCode::FileChanged, ""),
    };
    CommandError::new(code, detail)
}

const fn lock_name(lock: EditLock) -> &'static str {
    match lock {
        EditLock::Ingest => "ingest",
        EditLock::Finalize => "finalize",
        EditLock::Note => "note",
    }
}

/// 위키화·확정·노트 쓰기 진행 — 그 일이 도는 동안 편집 저장을 거절한다
fn edit_lock(state: &AppState, dir: &Path) -> Option<EditLock> {
    state.activity_holder(dir)
}

fn write(
    state: &AppState,
    rel: &str,
    text: &str,
    base_hash: &str,
    kind: DocKind,
) -> Result<SavedDoc, CommandError> {
    let dir = open_dir(state)?;
    let git = state
        .git()
        .ok_or_else(|| CommandError::bare(ErrorCode::GitMissing))?;
    // 받기가 fetch 를 기다리는 사이에 커밋이 끼지 않게 같은 줄에 선다
    let _guard = state.vault_git_lock();
    let lock = edit_lock(state, &dir);
    match doki_vault::write_doc(git, &dir, rel, text, base_hash, kind, lock) {
        Ok(ok) => Ok(SavedDoc { hash: ok.hash }),
        Err(WriteError::Refused(r)) => Err(refusal(r)),
        Err(WriteError::Failed(detail)) => {
            crate::doki_warn!("could not save {rel}: {detail}");
            Err(CommandError::new(ErrorCode::SaveFailed, detail))
        }
    }
}

/// 편집 저장 — `edit: <slug>` 커밋. 잠금·충돌은 오류 코드로 거절
#[tauri::command(async)]
#[specta::specta]
pub fn wiki_write_page(
    state: State<'_, AppState>,
    rel: String,
    text: String,
    base_hash: String,
) -> Result<SavedDoc, CommandError> {
    write(&state, &rel, &text, &base_hash, DocKind::Markdown)
}

/// 글·코드 파일 편집 저장 — md 는 `wiki_write_page` 로만
#[tauri::command(async)]
#[specta::specta]
pub fn vault_write_text(
    state: State<'_, AppState>,
    rel: String,
    text: String,
    base_hash: String,
) -> Result<SavedDoc, CommandError> {
    write(&state, &rel, &text, &base_hash, DocKind::Text)
}

/// 편집 잠금 — None 이면 저장할 수 있다
#[tauri::command(async)]
#[specta::specta]
pub fn wiki_get_edit_lock(state: State<'_, AppState>) -> Result<Option<EditLock>, CommandError> {
    let dir = open_dir(&state)?;
    Ok(edit_lock(&state, &dir))
}
// ---- 만들기·보관함으로 쓰기 (s08) ----

/// 번들 뼈대를 못 찾았을 때 "뼈대 없음" 사유에 적는 자리
const SKELETON_REL: &str = "resources/vault-kit/projects/doki-app/vault-skeleton";

fn skeleton_of(state: &AppState) -> PathBuf {
    state
        .skeleton()
        .map_or_else(|| PathBuf::from(SKELETON_REL), Path::to_path_buf)
}

fn git_of(state: &AppState) -> Result<&doki_git::Git, CommandError> {
    state
        .git()
        .ok_or_else(|| CommandError::bare(ErrorCode::GitMissing))
}

fn setup_failed(state: &AppState, dir: &Path, reason: SetupFailure) -> VaultStatus {
    with_error(
        state,
        VaultOpenError::SetupFailed {
            dir: dir.to_string_lossy().into_owned(),
            reason,
        },
    )
}

/// 새로 만든 보관함을 연다 — 보관함이 생기기 전에 받아 둔 첫 질문 답을 purpose.md 로 옮기고, 커밋이 끝난 뒤에만 설정에서 지운다
fn open_created(state: &AppState, dir: &Path) -> Result<VaultStatus, CommandError> {
    let answer = {
        let _guard = state.settings_lock();
        state.settings().load().onboarding_purpose()
    };
    if let (Some(answer), Some(git)) = (answer, state.git()) {
        let moved = {
            let _git = state.vault_git_lock();
            doki_vault::write_purpose(git, dir, &answer)
        };
        if moved {
            let _guard = state.settings_lock();
            if let Err(err) = state.settings().update(|s| {
                s.set_onboarding_purpose("");
            }) {
                crate::doki_warn!("could not clear the moved onboarding answer: {err}");
            }
        }
    }
    switch_to(state, dir)
}

/// 폴더를 골라 새 보관함을 만든다 — 빈 폴더면 그 자리, 아니면 그 안에 `Doki` 폴더. template 은 시작 템플릿 id
#[tauri::command(async)]
#[specta::specta]
pub fn vault_create(
    state: State<'_, AppState>,
    template: Option<String>,
) -> Result<VaultStatus, CommandError> {
    let Some(picked) = state.pick_folder() else {
        return Ok(status(&state));
    };
    let git = git_of(&state)?;
    let dir = match doki_vault::new_vault_dir(&picked, false) {
        Ok(dir) => dir,
        Err(err) => {
            crate::doki_warn!(
                "could not make a vault folder in {}: {err}",
                picked.display()
            );
            return Ok(setup_failed(&state, &picked, SetupFailure::SeedFailed));
        }
    };
    let made = {
        let _git = state.vault_git_lock();
        doki_vault::create_vault(git, &dir, &skeleton_of(&state), template.as_deref())
    };
    match made {
        Ok(()) => open_created(&state, &dir),
        Err(reason) => {
            // 고른 폴더 안에 이번에 만든 빈 `Doki` 폴더는 치운다(비어 있을 때만 지워진다)
            if dir != picked {
                let _ = std::fs::remove_dir(&dir);
            }
            Ok(setup_failed(&state, &dir, reason))
        }
    }
}

/// 첫 실행 보관함 — 문서 폴더(pick_parent 면 고른 곳 안에)에 만들어 연다. github 이면 템플릿으로 내 비공개 저장소를 만들어 받는다
#[tauri::command(async)]
#[specta::specta]
pub fn vault_create_starter(
    state: State<'_, AppState>,
    pick_parent: bool,
    github: Option<bool>,
) -> Result<VaultStatus, CommandError> {
    let parent = if pick_parent {
        match state.pick_folder() {
            Some(dir) => dir,
            None => return Ok(status(&state)),
        }
    } else {
        match state.vault_parent() {
            Some(dir) => dir.to_path_buf(),
            None => {
                return Ok(with_error(
                    &state,
                    VaultOpenError::ParentFailed {
                        path: String::new(),
                    },
                ));
            }
        }
    };
    if let Err(err) = std::fs::create_dir_all(&parent) {
        return Ok(parent_failed(&state, &parent, &err));
    }
    let git = git_of(&state)?;
    if github == Some(true) {
        return starter_on_github(&state, git, &parent);
    }
    let dir = match doki_vault::new_vault_dir(&parent, true) {
        Ok(dir) => dir,
        Err(err) => return Ok(parent_failed(&state, &parent, &err)),
    };
    let made = {
        let _git = state.vault_git_lock();
        doki_vault::create_vault(git, &dir, &skeleton_of(&state), None)
    };
    match made {
        Ok(()) => Ok(VaultStatus {
            starter: Some(Starter {
                via: StarterVia::Local,
                repo: None,
                publish_error: None,
            }),
            ..open_created(&state, &dir)?
        }),
        Err(reason) => Ok(setup_failed(&state, &dir, reason)),
    }
}

fn parent_failed(state: &AppState, parent: &Path, err: &std::io::Error) -> VaultStatus {
    crate::doki_warn!(
        "could not make the vault parent {}: {err}",
        parent.display()
    );
    with_error(
        state,
        VaultOpenError::ParentFailed {
            path: parent.to_string_lossy().into_owned(),
        },
    )
}

/// 막 만든 저장소는 내용이 늦게 찰 수 있다 — 이만큼 다시 받는다(사이사이 `AppState::clone_wait`, 앱은 3초)
const STARTER_CLONE_TRIES: u32 = 5;

/// 첫 실행에 만들었지만 아직 받지 못한 저장소 — 다시 눌렀을 때 새로 만들지 않고 이것을 받는다
fn remember_starter(state: &AppState, repo: Option<&str>) {
    let _guard = state.settings_lock();
    if let Err(err) = state.settings().update(|s| s.set_onboarding_repo(repo)) {
        crate::doki_warn!("could not remember the first-run repo: {err}");
    }
}

/// GitHub 을 연결한 첫 실행(Electron 판 `template-vault.ts`) — 템플릿으로 내 비공개 저장소를 만들어 문서 폴더의 새 폴더로 받는다.
/// 템플릿이 안 보이면 앱 뼈대로 만들고 새 비공개 저장소에 올린다. 아이디를 확인하지 못하면 아무것도 만들지 않는다
fn starter_on_github(
    state: &AppState,
    git: &Git,
    parent: &Path,
) -> Result<VaultStatus, CommandError> {
    let team = state.team();
    let endpoints = team.auth.endpoints();
    let token = team.auth.token();
    // 아이디를 모르면(로그인 풀림·오프라인) 말없이 이 컴퓨터에만 만들지 않는다
    let Some(login) = token
        .as_deref()
        .and_then(|token| fetch_github_user(endpoints, Some(token)))
        .map(|user| user.login)
    else {
        return Ok(with_error(state, VaultOpenError::LoginUnchecked));
    };
    let remembered = {
        let _guard = state.settings_lock();
        state.settings().load().onboarding_repo()
    };
    // 다른 계정으로 다시 로그인했으면 그 계정이 만들던 저장소는 받지 않는다
    let owned = remembered.filter(|repo| {
        is_full_name(repo)
            && repo
                .split('/')
                .next()
                .is_some_and(|owner| owner.eq_ignore_ascii_case(&login))
    });
    let was_remembered = owned.is_some();
    let repo = match owned {
        Some(repo) => repo,
        None => match generate_from_template(endpoints, token.as_deref(), VAULT_TEMPLATE, &login) {
            Ok(Generated::Repo(repo)) => {
                remember_starter(state, Some(&repo));
                repo
            }
            Ok(Generated::TemplateHidden(detail)) => {
                // 템플릿을 옮기거나 지우면 모두가 말없이 이 길로 온다 — 원인은 기록에 남긴다
                crate::doki_warn!(
                    "template {VAULT_TEMPLATE} unavailable, using the bundled skeleton: {detail:?}"
                );
                return from_skeleton(state, git, parent, &login);
            }
            Err(failure) => return Ok(with_error(state, VaultOpenError::Starter { failure })),
        },
    };
    let dir = match doki_vault::new_vault_dir(parent, true) {
        Ok(dir) => dir,
        Err(err) => return Ok(parent_failed(state, parent, &err)),
    };
    let url = format!("https://github.com/{repo}.git");
    let mut cloned = clone_vault_into(git, &url, &dir);
    for _ in 1..STARTER_CLONE_TRIES {
        if !matches!(cloned, Err(CloneFailure::Empty | CloneFailure::NotFound)) {
            break;
        }
        state.clone_wait();
        cloned = clone_vault_into(git, &url, &dir);
    }
    match cloned {
        Ok(dir) => {
            remember_starter(state, None);
            opened_on_github(state, git, &dir, StarterVia::Template, Some(repo), None)
        }
        Err(reason) => {
            // 받을 자리로 만든 빈 폴더는 치운다(비어 있을 때만 지워진다)
            let _ = std::fs::remove_dir(&dir);
            // 보관함이 아니면 다시 받아도 같다 — 기억을 지워 다음에 새로 만든다. 기억해 두었던 저장소가 안 보이면 사람이 지운 것이다.
            // 방금 만든 저장소가 안 보이는 것은 GitHub 이 늦는 것이라 기억해 두고 같은 저장소를 다시 받는다
            if matches!(reason, CloneFailure::NotVault { .. })
                || (was_remembered && reason == CloneFailure::NotFound)
            {
                remember_starter(state, None);
            }
            Ok(with_error(state, VaultOpenError::Clone { reason }))
        }
    }
}

/// 템플릿을 볼 수 없을 때 — 앱 뼈대로 만들고 `doki`(겹치면 -2…) 비공개 저장소에 올린다. 올리지 못해도 보관함은 연다
fn from_skeleton(
    state: &AppState,
    git: &Git,
    parent: &Path,
    login: &str,
) -> Result<VaultStatus, CommandError> {
    let dir = match doki_vault::new_vault_dir(parent, true) {
        Ok(dir) => dir,
        Err(err) => return Ok(parent_failed(state, parent, &err)),
    };
    let made = {
        let _git = state.vault_git_lock();
        doki_vault::create_vault(git, &dir, &skeleton_of(state), None)
    };
    if let Err(reason) = made {
        return Ok(setup_failed(state, &dir, reason));
    }
    let (repo, publish_error) = publish_skeleton(state, &dir, login);
    opened_on_github(state, git, &dir, StarterVia::Skeleton, repo, publish_error)
}

/// 새 비공개 저장소를 만들어 잇고 처음 올린다 — 이름이 겹치면 다음 번호
fn publish_skeleton(
    state: &AppState,
    dir: &Path,
    login: &str,
) -> (Option<String>, Option<StarterPublishError>) {
    let team = state.team();
    let token = team.auth.token();
    for n in 1..=STARTER_NAME_TRIES {
        let name = starter_repo_name(n);
        let url = match create_team_repo(team.auth.endpoints(), token.as_deref(), None, &name) {
            Ok(url) => url,
            Err(failure) if failure.why == RepoWhy::RepoExists => continue,
            Err(failure) => return (None, Some(StarterPublishError::Repo { failure })),
        };
        let repo = format!("{login}/{name}");
        // 저장소는 GitHub 에 생겼다 — 잇지 못해도 보관함은 열고, 올리지 못한 것은 "GitHub에 올리기" 걸음으로 남긴다
        let linked = state
            .sync_ctx(dir)
            .map(|ctx| crate::commands::team::link_and_push(&ctx, &url));
        return match linked {
            Some(Err(reason)) => (Some(repo), Some(StarterPublishError::Push { reason })),
            _ => (Some(repo), None),
        };
    }
    let failure = RepoFailure {
        why: RepoWhy::StarterTaken {
            name: STARTER_REPO.into(),
            tries: STARTER_NAME_TRIES,
        },
        detail: None,
        link: None,
    };
    (None, Some(StarterPublishError::Repo { failure }))
}

/// 첫 실행 보관함을 연다 — 저장소에 이어져 있으면 방향 문서 커밋까지 올린다
fn opened_on_github(
    state: &AppState,
    git: &Git,
    dir: &Path,
    via: StarterVia,
    repo: Option<String>,
    publish_error: Option<StarterPublishError>,
) -> Result<VaultStatus, CommandError> {
    let opened = open_created(state, dir)?;
    // 방향 문서는 연 뒤에 커밋된다 — 같이 올려 두지 않으면 혼자 쓰는 저장소에 "팀에 확인 요청 보내기" 가 뜬다.
    // 못 올려도 보관함은 열렸다: 다음 승인·지금 올리기가 같이 싣는다
    if repo.is_some() && publish_error.is_none() {
        let _git = state.vault_git_lock();
        if let Err(reason) = doki_github::remote::push_vault(git, dir) {
            crate::doki_warn!("could not push the purpose document: {reason:?}");
        }
    }
    Ok(VaultStatus {
        starter: Some(Starter {
            via,
            repo,
            publish_error,
        }),
        ..opened
    })
}

/// 지금 열린 뼈대 없는 폴더 — 보관함으로 쓰기의 유일한 대상(화면은 경로를 보내지 않는다)
fn adopt_target(state: &AppState) -> Option<PathBuf> {
    let current = status(state);
    if current.kind != Some(VaultKind::Generic) {
        return None;
    }
    current.vault_dir.map(PathBuf::from)
}

/// 열린 폴더를 그대로 두고 보관함으로 쓴다 — 뼈대 중 없는 것을 더하고 노트 사본을 대기함에. 이미 보관함이면 거절
#[tauri::command(async)]
#[specta::specta]
pub fn vault_adopt(state: State<'_, AppState>) -> Result<VaultStatus, CommandError> {
    let Some(dir) = adopt_target(&state) else {
        return Ok(with_error(&state, VaultOpenError::PickAdoptFirst));
    };
    let git = git_of(&state)?;
    let adopted = {
        let _git = state.vault_git_lock();
        doki_vault::adopt_vault(git, &dir, &skeleton_of(&state))
    };
    match adopted {
        Ok(adopted) => Ok(VaultStatus {
            adopted: Some(adopted),
            ..switch_to(&state, &dir)?
        }),
        Err(reason) => Ok(setup_failed(&state, &dir, reason)),
    }
}

/// 보관함으로 쓰기 미리보기 — 파일을 쓰지 않는다. 대상이 없으면 None
#[tauri::command(async)]
#[specta::specta]
pub fn vault_adopt_preview(state: State<'_, AppState>) -> Option<AdoptPreview> {
    let dir = adopt_target(&state)?;
    doki_vault::adopt_preview(&dir, &skeleton_of(&state))
}

// ---- 문서 기록 (s08) ----

/// 기록을 볼 수 있는 문서 — 보관함 안의 글자 파일만
fn history_target(state: &AppState, rel: &str) -> Result<PathBuf, CommandError> {
    let dir = open_dir(state)?;
    if !doki_vault::is_history_file(rel) || doki_vault::resolve_in_vault(&dir, rel).is_none() {
        return Err(CommandError::bare(ErrorCode::BadPath));
    }
    Ok(dir)
}

/// 문서 기록 — 새것부터 버전 목록(이름이 바뀌기 전 기록 포함). 읽기만 한다
#[tauri::command(async)]
#[specta::specta]
pub fn wiki_doc_history(
    state: State<'_, AppState>,
    rel: String,
) -> Result<DocHistory, CommandError> {
    let dir = history_target(&state, &rel)?;
    let git = git_of(&state)?;
    doki_vault::doc_history(git, &dir, &rel).map_err(|err| {
        crate::doki_warn!("could not read the history of {rel}: {err}");
        CommandError::new(ErrorCode::HistoryFailed, err)
    })
}

/// 그 버전의 글 — 되돌리기는 화면이 이 글을 `wiki_write_page` 로 저장한다(편집 저장과 같은 확인)
#[tauri::command(async)]
#[specta::specta]
pub fn wiki_doc_at(
    state: State<'_, AppState>,
    rel: String,
    rev: String,
) -> Result<String, CommandError> {
    let dir = history_target(&state, &rel)?;
    let git = git_of(&state)?;
    match doki_vault::doc_at(git, &dir, &rel, &rev) {
        Ok(Some(text)) => Ok(text),
        Ok(None) => Err(CommandError::bare(ErrorCode::VersionMissing)),
        Err(err) => {
            crate::doki_warn!("could not read {rel} at {rev}: {err}");
            Err(CommandError::new(ErrorCode::VersionFailed, err))
        }
    }
}
