//! 앱 전체가 함께 쓰는 상태 — 명령은 런타임에 묶이지 않게 `State<AppState>` 만 받는다
//! (이벤트도 여기 든 `emit` 으로 보낸다 — 테스트는 mock runtime 으로 같은 명령을 부른다). ui-hangul-ignore: 주석

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use doki_chat::claude::{ClaudeSessionOptions, open_claude_session};
use doki_chat::codex::{CodexSessionOptions, open_codex_session};
use doki_chat::pi::{PiSessionOptions, open_pi_session};
use doki_chat::session::SessionSpec;
use doki_chat::{ChatService, ChatSessions, ChatStore};
use doki_cli::EngineKind;
use doki_cli::install::Installer;
use doki_cli::resolve::Env;
use doki_cli::usage::{ClaudeCredentials, UsageReader, UsageSource};
use doki_engine::oneshot::OneShot;
use doki_git::Git;
use doki_ingest::queue::QueueStore;
use doki_note::{ChangeSet, NoteDesk, NoteRuns};
use doki_review::items::ReviewItemStore;
use doki_settings::{Language, Settings, SettingsStore, Theme};
use doki_vault::{EditLock, VaultWatcher, WatchOpts};
use doki_wiki::PageCache;
use serde::Serialize;
use specta::Type;

pub type Emit = Arc<dyn Fn(&str, serde_json::Value) + Send + Sync>;

/// 웹 탭 상태를 `web:state` 로 내보낸다
fn web_state_emitter(emit: &Emit) -> doki_web::tabs::EmitState {
    let emit = Arc::clone(emit);
    Arc::new(move |state| match serde_json::to_value(state) {
        Ok(value) => emit(crate::events::WEB_STATE, value),
        Err(err) => crate::doki_warn!("web state payload: {err}"),
    })
}
type PickFolder = Box<dyn Fn() -> Option<PathBuf> + Send + Sync>;
/// 넣을 파일 고르기 창(여러 개) — 앱은 OS 창, 테스트는 정해 둔 경로. 취소면 None
type PickFiles = Box<dyn Fn() -> Option<Vec<PathBuf>> + Send + Sync>;
/// 휴지통으로 보내기 — 앱은 OS 휴지통, 테스트는 임시 폴더로(OS 휴지통을 더럽히지 않게). 실패는 원문 문자열
type TrashItem = Box<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;
type PickSave = Box<dyn Fn(&crate::diag::SaveText) -> Option<PathBuf> + Send + Sync>;
type Confirm = Box<dyn Fn(&crate::diag::ConfirmText) -> bool + Send + Sync>;
type OpenPath = Box<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;
type Opener = Box<dyn Fn(crate::opener::OpenRequest) -> Result<(), String> + Send + Sync>;
/// 보관함을 새 창(새 프로세스)에 띄우기 — 앱은 실행 파일을 다시 띄우고, 테스트는 받은 폴더를 기록한다. 실패는 원문 문자열
type SpawnWindow = Box<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;
type WindowCloser = Box<dyn Fn(crate::commands::open::CloseAction) + Send + Sync>;
type DevTools = Box<dyn Fn() -> Result<(), String> + Send + Sync>;
type Badge = Arc<dyn Fn(Option<u32>) + Send + Sync>;
type MiniAppOpener =
    Box<dyn Fn(&crate::miniapp::MiniAppWindow) -> Result<(), String> + Send + Sync>;

/// Node 의 `process.platform` 값 — 렌더러 `AppInfo.platform` 과 같은 이름
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Darwin,
    Win32,
    Linux,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Darwin
        } else if cfg!(windows) {
            Self::Win32
        } else {
            Self::Linux
        }
    }
}

/// 창 닫기 요청의 처분
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseVerdict {
    /// 그대로 닫는다
    Allow,
    /// 닫지 않고 숨긴다(macOS)
    Hide,
    /// 저장 안 한 글 때문에 막는다 — 렌더러가 묻는다
    Block,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub platform: Platform,
    /// 셸 이름과 버전(`tauri 2.x`)
    pub runtime_version: String,
}

impl AppInfo {
    pub fn current(version: &str) -> Self {
        Self {
            version: version.to_string(),
            platform: Platform::current(),
            runtime_version: format!("tauri {}", tauri::VERSION),
        }
    }
}

/// 첫 페인트 전에 렌더러가 읽는 값 — `window.__DOKI_BOOT__`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BootState {
    pub theme: Theme,
    pub language: Language,
    /// 보관함 파일 주소의 앞부분 — mac 은 `vault://localhost`, Windows WebView2 는 `http://vault.localhost`.
    /// 렌더러는 이 값으로만 주소를 만든다(`shared/vault-file-types.ts` `vaultUrl`)
    pub vault_origin: String,
    /// 설정에 고른 보관함 폴더가 있고 지금 있다 — 없으면 첫 탭을 시작하기로 연다.
    /// "시작하기를 끝냈다" 기록(webview localStorage)은 사용자 데이터·보관함과 따로 남아서, 그것만 보면
    /// 새 사용자 데이터나 지워진 보관함에서도 빈 문서 자리로 연다(2026-12-01)
    pub has_vault: bool,
}

/// 이 OS 의 webview 가 커스텀 프로토콜을 서빙하는 주소 꼴
pub fn vault_origin() -> &'static str {
    if cfg!(windows) {
        "http://vault.localhost"
    } else {
        "vault://localhost"
    }
}

/// 열린 보관함 — 감시는 보관함을 바꾸거나 앱을 닫을 때 함께 멈춘다
struct OpenVault {
    dir: PathBuf,
    _watcher: VaultWatcher,
}

/// 보관함마다 그 보관함을 쓰는 일(위키화·확정·노트 쓰기) — 서로 배타다(Electron 판 `vault-activity.ts`)
type Activity = Arc<Mutex<HashMap<PathBuf, EditLock>>>;

type IngestRuns = Arc<Mutex<HashMap<PathBuf, Arc<IngestRun>>>>;

/// 활동 칸과 그 알림 — 칸을 쥔 값(`ActivityGuard`)이 앱 상태를 빌리지 않고 놓을 수 있게 묶어 둔다
#[derive(Clone)]
struct Board {
    active: Activity,
    ingest_runs: IngestRuns,
    emit: Emit,
}

impl Board {
    /// 칸을 잡고 같은 잠금 아래에서 `also` 를 한다. 잠금 순서는 activity → ingest_runs 하나뿐이다
    fn claim(
        &self,
        dir: &Path,
        kind: EditLock,
        also: impl FnOnce(),
    ) -> Result<ActivityGuard, EditLock> {
        let mut active = lock(&self.active);
        if let Some(holder) = active.get(dir) {
            return Err(*holder);
        }
        active.insert(dir.to_path_buf(), kind);
        also();
        self.notify(&active, dir);
        drop(active);
        Ok(ActivityGuard {
            board: self.clone(),
            dir: dir.to_path_buf(),
            kind,
        })
    }

    /// 진행 표시(위키화·확정 중인가)를 알린다 — 옛 판 `activity:changed`. 활동 잠금을 쥔 채 부른다
    fn notify(&self, active: &HashMap<PathBuf, EditLock>, dir: &Path) {
        let busy = matches!(active.get(dir), Some(EditLock::Ingest | EditLock::Finalize));
        (self.emit)(crate::events::ACTIVITY_CHANGED, serde_json::json!(busy));
    }
}

/// 노트 쓰기 창구가 잡는 활동 칸 — 위키화·확정과 배타
impl doki_note::Activity for Board {
    fn begin_note(&self, vault: &Path) -> Result<Box<dyn std::any::Any + Send>, doki_note::Holder> {
        match self.claim(vault, EditLock::Note, || {}) {
            Ok(guard) => Ok(Box::new(guard)),
            Err(EditLock::Note) => Err(doki_note::Holder::Note),
            Err(_) => Err(doki_note::Holder::Other),
        }
    }
}

/// 보관함을 쓰는 일 하나 — 놓으면 칸을 비우고 진행 표시를 다시 알린다
pub struct ActivityGuard {
    board: Board,
    dir: PathBuf,
    kind: EditLock,
}

impl Drop for ActivityGuard {
    fn drop(&mut self) {
        let mut active = lock(&self.board.active);
        if active.get(&self.dir) == Some(&self.kind) {
            active.remove(&self.dir);
            if self.kind == EditLock::Ingest {
                lock(&self.board.ingest_runs).remove(&self.dir);
            }
        }
        // 잠금 안에서 알린다 — 시작·끝이 겹쳐도 마지막 알림이 지금 상태다
        self.board.notify(&active, &self.dir);
    }
}

/// 도는 위키화 하나 — 실행마다 새로 만든다(다른 보관함·다음 실행이 이 취소를 지우지 않게).
/// 엔진을 만들기 전(CLI 확인 중)에 온 취소도 놓치지 않는다
#[derive(Default)]
pub struct IngestRun {
    canceled: AtomicBool,
    running: Mutex<Option<Arc<OneShot>>>,
}

impl IngestRun {
    pub fn cancel(&self) {
        self.canceled.store(true, Ordering::SeqCst);
        if let Some(running) = lock(&self.running).as_ref() {
            running.cancel();
        }
    }

    pub fn is_canceled(&self) -> bool {
        self.canceled.load(Ordering::SeqCst)
    }

    /// 지금 도는 초안 엔진 — 취소가 이것을 끊는다
    pub fn set_running(&self, running: Option<Arc<OneShot>>) {
        *lock(&self.running) = running;
    }
}

/// 잠금은 데이터의 일관성을 깨는 도중에 패닉하지 않는다 — 다른 명령이 패닉했어도 이어서 쓴다
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 감시 묶음 간격(Electron 판 300ms)
const WATCH_DEBOUNCE: Duration = Duration::from_millis(300);

pub struct AppState {
    settings: SettingsStore,
    /// settings.json 읽고-고치고-쓰기를 한 줄로 세운다 — 두 명령이 겹쳐 한쪽 변경을 잃지 않게
    settings_lock: Mutex<()>,
    info: AppInfo,
    emit: Emit,
    /// 앱에 실린 git — 찾지 못했으면 None(저장·커밋이 `git-missing` 으로 끝난다)
    git: Option<Arc<Git>>,
    vault: Mutex<Option<OpenVault>>,
    /// 보관함 git 쓰기를 한 줄로 세운다(Electron 판 `withVaultGit`) — 노트 쓰기 창구도 같은 잠금을 쥔다
    vault_git_lock: Arc<Mutex<()>>,
    /// 폴더 고르기 창 — 앱은 OS 창, 테스트는 정해 둔 폴더
    pick_folder: PickFolder,
    pick_files: PickFiles,
    trash_item: TrashItem,
    /// 앱에 실린 보관함 뼈대(vault-kit) — 찾지 못했으면 None(만들기·보관함으로 쓰기가 "뼈대 없음" 으로 끝난다)
    skeleton: Option<PathBuf>,
    /// 첫 실행 보관함을 둘 곳(문서 폴더) — 테스트는 임시 폴더
    vault_parent: Option<PathBuf>,
    /// 막 만든 첫 실행 저장소를 다시 받기 전에 쉰다 — 앱은 3초, 테스트는 쉬지 않고 센다
    clone_wait: Arc<dyn Fn() + Send + Sync>,
    /// 문서 파싱 캐시 — 위키 목록·문서 목록·태그·검색이 같이 쓴다(바뀌지 않은 파일은 다시 읽지 않는다)
    pages: PageCache,
    /// 엔진 CLI 가 받는 환경의 바탕 — 앱은 띄울 때의 환경, 테스트는 정해 둔 PATH·HOME
    base_env: Env,
    /// 엔진 CLI 설치 — 엔진마다 하나, 앱이 꺼질 때 끊는다
    installer: Installer,
    /// 테스트·e2e 주입구(`DOKI_INSTALL_CMD_<ENGINE>`) — 없으면 정본 표의 설치 명령
    install_commands: Vec<(EngineKind, String)>,
    /// 계정 사용량 — 캐시와 겹친 요청 합치기가 이 안에 있다
    usage: UsageReader,
    /// pi·opencode 의 모델 목록 — 준비 상태와 모델 고르기가 같이 본다
    models: doki_cli::models::ModelCache,
    /// 보관함을 쓰는 일(편집 저장·클리핑·감시·노트 쓰기가 같은 값을 본다)과
    /// 도는 위키화 — 보관함마다 하나(활동 칸과 같은 잠금 아래에서 만들고 지운다)
    board: Board,
    /// 마지막 위키화의 항목별 상태(`<앱 데이터>/ingest-queue`)
    ingest_queue: QueueStore,
    /// 점검 탭 검토 항목(`<앱 데이터>/review-items`)
    review_items: ReviewItemStore,
    /// 채팅 — 대화 저장(`<앱 데이터>/chats`)·실행 중 상태
    chat: Arc<ChatService>,
    /// 대화마다 켜 둔 AI 프로그램(최대 3개·10분 쉬면 끔)
    chat_sessions: ChatSessions,
    /// 보관함 선언 도구 열기 — 확인·실행·띄운 자식(`crate::launcher`)
    launcher: Arc<crate::launcher::LaunchDesk>,
    /// 앱에 실린 보관함 MCP 서버 실행 파일(`doki-mcp`) — 찾지 못했으면 None(Claude 연결이 "서버 없음" 으로 끝난다)
    mcp_server: Option<PathBuf>,
    /// GitHub 로그인·팀 변경 받기·내 수정 보내기
    team: Arc<crate::team::TeamDesk>,
    /// AI 점검·합치기 제안 — 무거운 작업 칸과 도는 엔진
    lint: crate::lint::LintDesk,
    /// 선택 영역 고치기 — 한 번에 하나, 도는 엔진
    inline: crate::inline::InlineDesk,
    /// 진단 기록·렌더러 오류·개발자 모드(`<앱 데이터>/logs`)
    diag: crate::diag::DiagDesk,
    /// 진단 정보 저장 창 — 앱은 OS 창, 테스트는 정해 둔 파일
    pick_save: PickSave,
    /// 개발자 모드를 켜기 전에 묻는 창 — 앱은 OS 창, 테스트는 정해 둔 답
    confirm: Confirm,
    /// 폴더를 파일 관리자로 연다
    open_path: OpenPath,
    /// 바깥 열기(주소·파일·Finder 에서 보기) — 앱은 OS, 테스트는 기록
    opener: Opener,
    /// 앱 창 닫기·앱 끝내기 — 앱은 창 핸들, 테스트는 아무것도 안 한다
    window_closer: WindowCloser,
    /// 새 창 열기 — 보관함 폴더를 받아 새 앱 프로세스를 띄운다
    spawn_window: SpawnWindow,
    /// 앱 창의 개발자 도구
    devtools: DevTools,
    /// Dock 배지 — 팀 변경 받기 상태가 나갈 때마다 받을 수를 싣는다
    badge: Arc<Mutex<Option<Badge>>>,
    /// 종료(⌘Q)가 시작됐다 — 그 뒤의 창 닫기는 숨기지 않는다
    quitting: Arc<AtomicBool>,
    /// 편집기에 저장 안 한 글이 있다 — 렌더러가 바뀔 때마다 밀어 준다. 있으면 창 닫기·종료를 막고 묻는다
    editor_dirty: AtomicBool,
    /// 막아 둔 종료(⌘Q·Dock)가 있다 — 버리기를 고르면 `close_window` 가 그 종료를 잇는다
    pending_quit: AtomicBool,
    /// 앱 업데이트 — 확인·받기·설치와 상태(꺼진 앱은 `Off`)
    update: crate::update::UpdateDesk,
    /// 미니앱 창 띄우기 — 앱은 새 창(이미 있으면 앞으로), 테스트는 기록
    miniapp_opener: MiniAppOpener,
    /// MCP 서버 연결 시험의 시간 제한 — 앱은 옛 판과 같은 10초, 테스트는 짧게
    mcp_probe_timeout: Duration,
    /// 웹 탭 — 탭 id 별 자식 webview 의 상태와 규칙(실물은 `web::TauriWebPort`, 테스트는 가짜)
    web: Arc<doki_web::tabs::Tabs>,
}

/// e2e 가 설치 명령을 가짜 설치기로 바꾸는 환경 변수 접두(환경을 쥔 쪽은 이미 무엇이든 실행한다)
pub const INSTALL_CMD_ENV: &str = "DOKI_INSTALL_CMD_";

/// 사용자 PC 의 Claude Code 자격증명 자리 — `CLAUDE_CONFIG_DIR` 또는 홈의 `.claude`
fn claude_credentials(env: &Env) -> ClaudeCredentials {
    let home = env.get("HOME").or_else(|| env.get("USERPROFILE"));
    ClaudeCredentials {
        config_dir: env
            .get("CLAUDE_CONFIG_DIR")
            .map(PathBuf::from)
            .or_else(|| home.map(|h| PathBuf::from(h).join(".claude"))),
    }
}

impl AppState {
    pub fn new(
        settings: SettingsStore,
        info: AppInfo,
        emit: impl Fn(&str, serde_json::Value) + Send + Sync + 'static,
    ) -> Self {
        let quitting = Arc::new(AtomicBool::new(false));
        let ingest_queue = QueueStore::new(settings.dir());
        let launcher_dir = settings.dir().to_path_buf();
        let review_items = ReviewItemStore::new(settings.dir());
        let team = Arc::new(crate::team::TeamDesk::in_memory(settings.dir()));
        let badge: Arc<Mutex<Option<Badge>>> = Arc::default();
        let raw: Emit = Arc::new(emit);
        // 팀 변경 받기 상태는 어느 길로 나가든(명령·살펴보기·받기 진행) 여기를 지난다 — 배지가 화면 수와 같다
        let emit: Emit = {
            let badge = Arc::clone(&badge);
            Arc::new(move |event: &str, payload: serde_json::Value| {
                if event == crate::events::SYNC_CHANGED
                    && let Some(behind) = payload.get("behind").and_then(serde_json::Value::as_u64)
                    && let Some(show) = lock(&badge).clone()
                {
                    show(crate::diag::dock_badge(behind));
                }
                raw(event, payload);
            })
        };
        let diag = crate::diag::DiagDesk::new(settings.dir(), None, false);
        let chat_emit = Arc::clone(&emit);
        let chat = ChatService::new(
            ChatStore::new(settings.dir()),
            Arc::new(move |id: &str, event| {
                chat_emit(
                    crate::events::CHAT_EVENT,
                    serde_json::json!({ "conversationId": id, "event": event }),
                );
            }),
        );
        // 엔진 고르기는 명령이 한다 — 풀은 세션 spec 의 엔진대로 여는 법만 안다
        let data_dir = settings.dir().to_path_buf();
        let chat_sessions = ChatSessions::new(Arc::new(move |spec| {
            match EngineKind::from_name(&spec.engine).unwrap_or(EngineKind::Claude) {
                EngineKind::Claude => open_claude_session(spec, ClaudeSessionOptions::default()),
                EngineKind::Codex => open_codex_session(spec, CodexSessionOptions::default()),
                EngineKind::Pi => {
                    // 승인 카드는 확장이 묻는다 — 못 쓰면 세션은 읽기 도구만 받는다
                    let extension = doki_engine::pi::write_pi_extension(&data_dir)
                        .map_err(|err| crate::doki_warn!("could not write the pi extension: {err}"))
                        .ok();
                    open_pi_session(spec, PiSessionOptions { extension })
                }
                // s05 가 opencode serve 세션으로 바꾼다 — 그 전까지는 띄울 실행 파일이 없어 세션 시작 실패로 끝난다
                EngineKind::Opencode => open_codex_session(
                    SessionSpec {
                        cli: PathBuf::new(),
                        ..spec
                    },
                    CodexSessionOptions::default(),
                ),
            }
        }));
        let launcher = Arc::new(crate::launcher::LaunchDesk::new(
            &launcher_dir,
            Arc::clone(&emit),
        ));
        Self {
            settings,
            settings_lock: Mutex::new(()),
            info,
            emit: Arc::clone(&emit),
            git: None,
            vault: Mutex::new(None),
            vault_git_lock: Arc::new(Mutex::new(())),
            pick_folder: Box::new(|| None),
            pick_files: Box::new(|| None),
            trash_item: Box::new(|path| trash::delete(path).map_err(|e| e.to_string())),
            skeleton: None,
            vault_parent: None,
            clone_wait: Arc::new(|| std::thread::sleep(std::time::Duration::from_secs(3))),
            pages: PageCache::default(),
            base_env: Env::new(),
            installer: Installer::new(),
            install_commands: Vec::new(),
            usage: UsageReader::new(Arc::new(claude_credentials(&Env::new()))),
            models: doki_cli::models::ModelCache::new(doki_cli::models::MODEL_CACHE_TTL),
            board: Board {
                active: Activity::default(),
                ingest_runs: IngestRuns::default(),
                emit: Arc::clone(&emit),
            },
            ingest_queue,
            review_items,
            chat,
            chat_sessions,
            launcher,
            mcp_server: None,
            team,
            lint: crate::lint::LintDesk::default(),
            inline: crate::inline::InlineDesk::default(),
            diag,
            pick_save: Box::new(|_| None),
            confirm: Box::new(|_| false),
            open_path: Box::new(crate::diag::open_in_file_manager),
            opener: Box::new(|req| crate::opener::open_in_os(&req)),
            window_closer: Box::new(|_| {}),
            spawn_window: Box::new(crate::launch::spawn_window_process),
            devtools: Box::new(|| Err("developer tools are not available".into())),
            badge,
            quitting: Arc::clone(&quitting),
            editor_dirty: AtomicBool::new(false),
            pending_quit: AtomicBool::new(false),
            update: crate::update::UpdateDesk::new(None, Arc::new(|_| {}), Arc::new(|_| {})),
            miniapp_opener: Box::new(|_| Err("no window".into())),
            mcp_probe_timeout: doki_engine::mcp_probe::DEFAULT_TIMEOUT,
            web: Arc::new(doki_web::tabs::Tabs::new(
                Arc::new(doki_web::tabs::NoPort),
                web_state_emitter(&emit),
            )),
        }
        .with_base_env(std::env::vars().collect())
    }

    /// 엔진 CLI 환경의 바탕과 그 안의 설치 명령 주입구·자격증명 자리를 함께 정한다
    pub fn with_base_env(mut self, env: Env) -> Self {
        self.install_commands = [
            EngineKind::Claude,
            EngineKind::Codex,
            EngineKind::Pi,
            EngineKind::Opencode,
        ]
        .into_iter()
        .filter_map(|engine| {
            let key = format!("{INSTALL_CMD_ENV}{}", engine.name().to_uppercase());
            env.get(&key)
                .filter(|v| !v.is_empty())
                .map(|v| (engine, v.clone()))
        })
        .collect();
        self.usage = UsageReader::new(Arc::new(claude_credentials(&env)));
        // 기록의 홈 경로는 ~ 로 줄인다 — 테스트는 정해 둔 HOME
        let home = env
            .get("HOME")
            .or_else(|| env.get("USERPROFILE"))
            .map(|h| h.to_string());
        let developer = self.settings.load().developer_mode();
        self.diag = crate::diag::DiagDesk::new(self.settings.dir(), home, developer);
        self.base_env = env;
        self
    }

    pub fn diag(&self) -> &crate::diag::DiagDesk {
        &self.diag
    }

    pub fn with_save_picker(
        mut self,
        pick: impl Fn(&crate::diag::SaveText) -> Option<PathBuf> + Send + Sync + 'static,
    ) -> Self {
        self.pick_save = Box::new(pick);
        self
    }

    pub fn pick_save(&self, text: &crate::diag::SaveText) -> Option<PathBuf> {
        (self.pick_save)(text)
    }

    pub fn with_confirm(
        mut self,
        confirm: impl Fn(&crate::diag::ConfirmText) -> bool + Send + Sync + 'static,
    ) -> Self {
        self.confirm = Box::new(confirm);
        self
    }

    pub fn confirm(&self, text: &crate::diag::ConfirmText) -> bool {
        (self.confirm)(text)
    }

    pub fn with_open_path(
        mut self,
        open: impl Fn(&Path) -> Result<(), String> + Send + Sync + 'static,
    ) -> Self {
        self.open_path = Box::new(open);
        self
    }

    pub fn open_path(&self, path: &Path) -> Result<(), String> {
        (self.open_path)(path)
    }

    pub fn with_opener(
        mut self,
        open: impl Fn(crate::opener::OpenRequest) -> Result<(), String> + Send + Sync + 'static,
    ) -> Self {
        self.opener = Box::new(open);
        self
    }

    pub fn open_elsewhere(&self, req: crate::opener::OpenRequest) -> Result<(), String> {
        (self.opener)(req)
    }

    /// 웹 탭 실물과 시계를 정한다 — 앱은 `TauriWebPort`·`Instant::now`, 시험은 가짜와 손으로 가는 시계
    pub fn with_web(
        mut self,
        port: Arc<dyn doki_web::tabs::WebPort>,
        now: doki_web::tabs::Clock,
    ) -> Self {
        self.web = Arc::new(
            doki_web::tabs::Tabs::new(port, web_state_emitter(&self.emit)).with_clock(now),
        );
        self
    }

    pub fn web(&self) -> &doki_web::tabs::Tabs {
        &self.web
    }

    /// 다른 스레드로 넘길 웹 탭 손잡이
    pub fn web_handle(&self) -> Arc<doki_web::tabs::Tabs> {
        Arc::clone(&self.web)
    }

    /// 웹 탭의 페이지가 새 창을 열려 했다 — 창을 열지 않고 렌더러가 그 주소의 새 웹 탭을 열게 알린다.
    /// 보이는 탭이 1초에 하나만(숨은 탭·되풀이는 사용자가 누른 것이 아니다), http(s) 만
    pub fn web_new_window(&self, tab: &str, url: &str) {
        if self.web_hand_off(tab, url) {
            self.emit(crate::events::WEB_OPEN_REQUEST, url);
        }
    }

    /// 웹 탭의 페이지가 파일 받기를 시작했다 — 앱 안에서 받지 않고 기본 브라우저로 넘긴다(새 창과 같은 규칙)
    pub fn web_download(&self, tab: &str, url: &str) {
        if self.web_hand_off(tab, url)
            && let Err(err) = self.open_elsewhere(crate::opener::OpenRequest::Url(url.to_string()))
        {
            crate::doki_warn!("hand a web tab download to the browser failed: {err}");
        }
    }

    /// http(s) 이고(먼저 봐서 간격을 쓰지 않는다) 넘길 때가 됐나
    fn web_hand_off(&self, tab: &str, url: &str) -> bool {
        tauri::Url::parse(url).is_ok_and(|url| doki_web::is_web_url(&url)) && self.web.hand_off(tab)
    }

    pub fn with_window_closer(
        mut self,
        close: impl Fn(crate::commands::open::CloseAction) + Send + Sync + 'static,
    ) -> Self {
        self.window_closer = Box::new(close);
        self
    }

    pub fn with_spawn_window(
        mut self,
        spawn: impl Fn(&Path) -> Result<(), String> + Send + Sync + 'static,
    ) -> Self {
        self.spawn_window = Box::new(spawn);
        self
    }

    pub fn spawn_window(&self, dir: &Path) -> Result<(), String> {
        (self.spawn_window)(dir)
    }

    pub fn close_app_window(&self, action: crate::commands::open::CloseAction) {
        (self.window_closer)(action);
    }

    pub fn with_devtools(
        mut self,
        open: impl Fn() -> Result<(), String> + Send + Sync + 'static,
    ) -> Self {
        self.devtools = Box::new(open);
        self
    }

    pub fn open_devtools(&self) -> Result<(), String> {
        (self.devtools)()
    }

    pub fn with_miniapp_opener(
        mut self,
        open: impl Fn(&crate::miniapp::MiniAppWindow) -> Result<(), String> + Send + Sync + 'static,
    ) -> Self {
        self.miniapp_opener = Box::new(open);
        self
    }

    pub fn open_miniapp_window(
        &self,
        window: &crate::miniapp::MiniAppWindow,
    ) -> Result<(), String> {
        (self.miniapp_opener)(window)
    }

    /// Dock 배지를 그리는 손잡이 — 앱은 main 창, 테스트는 기록
    pub fn with_badge(self, show: impl Fn(Option<u32>) + Send + Sync + 'static) -> Self {
        *lock(&self.badge) = Some(Arc::new(show));
        self
    }

    /// 종료가 시작됐다 — 그 뒤 창 닫기는 숨기지 않고 닫는다
    pub fn quit_started(&self) {
        self.quitting.store(true, Ordering::SeqCst);
    }

    /// 종료가 멈췄다 — 설치가 실패했다
    pub fn quit_canceled(&self) {
        self.quitting.store(false, Ordering::SeqCst);
    }

    /// 업데이트를 켠다 — `port` 가 None 이면 꺼진 앱이다. 상태 변화는 `app:update-changed` 로 알린다
    pub fn with_updater(mut self, port: Option<Arc<dyn crate::update::UpdaterPort>>) -> Self {
        let emit = Arc::clone(&self.emit);
        let quitting = Arc::clone(&self.quitting);
        self.update = crate::update::UpdateDesk::new(
            port,
            Arc::new(move |state| match serde_json::to_value(state) {
                Ok(value) => emit(crate::events::UPDATE_CHANGED, value),
                Err(err) => crate::doki_warn!("update state payload: {err}"),
            }),
            // 설치가 시작되면 종료 중이다(창 닫기가 숨기지 않는다) — 실패하면 거둔다
            Arc::new(move |on| quitting.store(on, Ordering::SeqCst)),
        );
        self
    }

    pub fn update(&self) -> &crate::update::UpdateDesk {
        &self.update
    }

    /// 렌더러가 편집 표시를 바꿨다
    pub fn set_editor_dirty(&self, dirty: bool) {
        self.editor_dirty.store(dirty, Ordering::SeqCst);
    }

    /// 창 닫기 요청을 어떻게 다룰까 — 저장 안 한 글이 있고 숨기지 않는 곳이면 막고 `app:close-blocked` 를 낸다
    pub fn close_verdict(&self) -> CloseVerdict {
        if self.hides_on_close() {
            CloseVerdict::Hide
        } else if self.editor_dirty.load(Ordering::SeqCst) {
            self.emit(
                crate::events::CLOSE_BLOCKED,
                serde_json::json!({ "action": "close" }),
            );
            CloseVerdict::Block
        } else {
            CloseVerdict::Allow
        }
    }

    /// 종료 요청(⌘Q·메뉴·Dock)을 막을까 — `code` 가 있으면 프로그램이 부른 exit(업데이트 재시작 등)라 막지 않는다.
    /// 저장 안 한 글이 있으면 막고 대기 표시를 세운 뒤 `app:close-blocked{quit}` 를 낸다. 아니면 종료가 시작된다
    pub fn quit_prevented(&self, code: Option<i32>) -> bool {
        if code.is_some() {
            return false;
        }
        if self.editor_dirty.load(Ordering::SeqCst) {
            self.pending_quit.store(true, Ordering::SeqCst);
            self.emit(
                crate::events::CLOSE_BLOCKED,
                serde_json::json!({ "action": "quit" }),
            );
            return true;
        }
        self.quit_started();
        false
    }

    /// 버리기를 고른 창 닫기 — 편집 표시를 풀고, 막아 둔 종료가 있으면 그 종료를 이을 행동을 돌려준다
    pub fn take_close_action(&self) -> crate::commands::open::CloseAction {
        self.editor_dirty.store(false, Ordering::SeqCst);
        if self.pending_quit.swap(false, Ordering::SeqCst) {
            crate::commands::open::CloseAction::Quit
        } else {
            crate::commands::open::close_action(self.is_quitting())
        }
    }

    /// 앱이 끝나는 중인가 — ⌘Q·업데이트 설치가 시작된 뒤
    pub fn is_quitting(&self) -> bool {
        self.quitting.load(Ordering::SeqCst)
    }

    /// 창 닫기를 숨기기로 바꿀까 — macOS 이고 종료 중이 아닐 때
    pub fn hides_on_close(&self) -> bool {
        crate::diag::hides_on_close(self.info.platform, self.quitting.load(Ordering::SeqCst))
    }

    pub fn with_usage_source(mut self, source: Arc<dyn UsageSource>) -> Self {
        self.usage = UsageReader::new(source);
        self
    }

    pub fn installer(&self) -> &Installer {
        &self.installer
    }

    pub fn usage(&self) -> &UsageReader {
        &self.usage
    }

    pub fn models(&self) -> &doki_cli::models::ModelCache {
        &self.models
    }

    /// 이 보관함의 위키화를 끊는다 — 돌고 있지 않으면 아무것도 하지 않는다
    pub fn cancel_ingest(&self, dir: &Path) {
        let run = lock(&self.board.ingest_runs).get(dir).cloned();
        if let Some(run) = run {
            run.cancel();
        }
    }

    /// 앱 종료 — 어느 보관함 일인지 묻지 않고 끊는다
    pub fn cancel_all_ingests(&self) {
        let runs: Vec<Arc<IngestRun>> = lock(&self.board.ingest_runs).values().cloned().collect();
        for run in runs {
            run.cancel();
        }
    }

    /// 위키화를 시작한다 — 칸을 잡는 것과 실행을 등록하는 것이 한 임계 구역이라 그 사이 취소를 잃지 않는다
    pub fn begin_ingest(&self, dir: &Path) -> Result<(ActivityGuard, Arc<IngestRun>), EditLock> {
        let run = Arc::new(IngestRun::default());
        let guard = self.board.claim(dir, EditLock::Ingest, || {
            lock(&self.board.ingest_runs).insert(dir.to_path_buf(), Arc::clone(&run));
        })?;
        Ok((guard, run))
    }

    pub fn ingest_queue(&self) -> &QueueStore {
        &self.ingest_queue
    }

    pub fn chat(&self) -> &Arc<ChatService> {
        &self.chat
    }

    pub fn chat_sessions(&self) -> &ChatSessions {
        &self.chat_sessions
    }

    pub fn lint(&self) -> &crate::lint::LintDesk {
        &self.lint
    }

    pub fn inline(&self) -> &crate::inline::InlineDesk {
        &self.inline
    }

    pub fn review_items(&self) -> &ReviewItemStore {
        &self.review_items
    }

    /// 보관함을 쓰는 일을 시작한다 — 같은 보관함에서 다른 일이 돌면 그 일
    pub fn begin_activity(&self, dir: &Path, kind: EditLock) -> Result<ActivityGuard, EditLock> {
        self.board.claim(dir, kind, || {})
    }

    /// 이 보관함을 쓰는 일 — 없으면 None
    pub fn activity_holder(&self, dir: &Path) -> Option<EditLock> {
        lock(&self.board.active).get(dir).copied()
    }

    pub fn install_command(&self, engine: EngineKind) -> Option<(String, Vec<String>)> {
        self.install_commands
            .iter()
            .find(|(e, _)| *e == engine)
            .map(|(_, file)| (file.clone(), Vec::new()))
    }

    pub fn emitter(&self) -> Emit {
        Arc::clone(&self.emit)
    }

    /// 엔진 CLI 가 받는 환경 — 앱 번들 git 을 PATH 앞에 둔다(에이전트의 `git` 호출). Windows 의 Claude Code 는
    /// Git Bash 를 요구하므로 번들 git 에 bash 가 있으면 `CLAUDE_CODE_GIT_BASH_PATH` 로 알려 준다
    pub fn cli_env(&self) -> Env {
        let base: Vec<(String, String)> = self.base_env.clone().into_iter().collect();
        let Some(git) = self.git.as_deref() else {
            return self.base_env.clone();
        };
        let mut env = git
            .runtime()
            .env(&base)
            .unwrap_or_else(|_| self.base_env.clone());
        if cfg!(windows) && !env.contains_key("CLAUDE_CODE_GIT_BASH_PATH") {
            let binary = git.runtime().binary();
            let root = binary.parent().and_then(Path::parent);
            let bash = root.and_then(|r| {
                [
                    r.join("usr").join("bin").join("bash.exe"),
                    r.join("bin").join("bash.exe"),
                ]
                .into_iter()
                .find(|p| p.is_file())
            });
            if let Some(bash) = bash {
                env.insert(
                    "CLAUDE_CODE_GIT_BASH_PATH".into(),
                    bash.to_string_lossy().into_owned(),
                );
            }
        }
        env
    }

    /// 읽기도 같은 잠금 아래 — 저장의 바꿔 넣기(rename)와 겹쳐 Windows 에서 공유 위반을 받지 않게
    pub fn load_settings(&self) -> Settings {
        let _guard = self.settings_lock();
        self.settings.load()
    }

    /// 읽고-고치고-쓰기를 한 줄로. 쓰지 못하면 `settings-write`
    pub fn update_settings<T>(
        &self,
        change: impl FnOnce(&mut Settings) -> T,
    ) -> Result<T, crate::error::CommandError> {
        let _guard = self.settings_lock();
        self.settings.update(change).map_err(|err| {
            crate::error::CommandError::new(
                crate::error::ErrorCode::SettingsWrite,
                format!("{}: {err}", self.settings.file().display()),
            )
        })
    }

    pub fn with_mcp_server(mut self, server: Option<PathBuf>) -> Self {
        self.mcp_server = server;
        self
    }

    pub fn with_mcp_probe_timeout(mut self, timeout: Duration) -> Self {
        self.mcp_probe_timeout = timeout;
        self
    }

    pub fn mcp_probe_timeout(&self) -> Duration {
        self.mcp_probe_timeout
    }

    /// 보관함 선언 도구 열기 — 명령·작업이 들고 갈 손잡이
    pub fn launcher(&self) -> Arc<crate::launcher::LaunchDesk> {
        Arc::clone(&self.launcher)
    }

    pub fn mcp_server(&self) -> Option<&Path> {
        self.mcp_server.as_deref()
    }

    /// 앱 데이터 폴더(설정·대화·스냅샷이 있는 곳)
    pub fn data_dir(&self) -> &Path {
        self.settings.dir()
    }

    /// 엔진 CLI 환경의 바탕 — 홈·APPDATA 등 사용자 PC 자리를 찾을 때
    pub fn base_env(&self) -> &Env {
        &self.base_env
    }

    /// 한 번이라도 Claude 에 연결했으면 고정 자리의 MCP 서버를 이 판으로 바꾼다 — 앱을 옮기거나 업데이트해도 등록이 산다
    pub fn refresh_mcp_launcher(&self) {
        let Some(bundled) = self.mcp_server() else {
            return;
        };
        match doki_mcp::register::refresh_launcher(bundled, self.data_dir()) {
            Ok(true) => crate::doki_warn!("updated the vault MCP server for Claude"),
            Ok(false) => {}
            Err(err) => crate::doki_warn!("could not update the vault MCP server: {err:?}"),
        }
    }

    pub fn with_skeleton(mut self, skeleton: Option<PathBuf>) -> Self {
        self.skeleton = skeleton;
        self
    }

    pub fn with_vault_parent(mut self, parent: Option<PathBuf>) -> Self {
        self.vault_parent = parent;
        self
    }

    pub fn skeleton(&self) -> Option<&Path> {
        self.skeleton.as_deref()
    }

    pub fn pages(&self) -> &PageCache {
        &self.pages
    }

    pub fn vault_parent(&self) -> Option<&Path> {
        self.vault_parent.as_deref()
    }

    pub fn with_clone_wait(mut self, wait: Arc<dyn Fn() + Send + Sync>) -> Self {
        self.clone_wait = wait;
        self
    }

    /// 막 만든 저장소를 다시 받기 전에 쉰다
    pub fn clone_wait(&self) {
        (self.clone_wait)();
    }

    /// git 을 정하고 노트 쓰기 창구(`<앱 데이터>/snapshots`)를 채팅에 붙인다 — git 이 없으면 채팅은 읽기 전용이다
    pub fn with_git(mut self, git: Option<Git>) -> Self {
        self.git = git.map(Arc::new);
        self.wire_token();
        let desk = self.git.as_ref().map(|git| {
            Arc::new(NoteDesk::new(
                NoteRuns::new(self.settings.dir().join("snapshots")),
                Arc::clone(git),
                Arc::clone(&self.vault_git_lock),
                Arc::new(self.board.clone()),
            ))
        });
        self.chat.set_notes(desk);
        self
    }

    /// 네트워크 git 이 읽는 토큰 — 로그인 창구의 것(github.com 으로 갈 때만 `doki-git` 이 싣는다)
    fn wire_token(&self) {
        if let Some(git) = &self.git {
            let auth = Arc::clone(&self.team.auth);
            git.set_token_source(Arc::new(move || auth.token()));
        }
    }

    /// GitHub 주소·토큰 보관을 바꾼다 — 시험은 가짜 GitHub·메모리 보관
    pub fn with_github(
        mut self,
        endpoints: doki_github::Endpoints,
        store: Arc<dyn doki_github::TokenStore>,
    ) -> Self {
        self.team = Arc::new(crate::team::TeamDesk::new(
            endpoints,
            store,
            self.settings.dir(),
        ));
        self.wire_token();
        self
    }

    /// 토큰 보관 자리 — 앱은 OS 키체인
    pub fn with_token_store(self, store: Arc<dyn doki_github::TokenStore>) -> Self {
        self.team.auth.set_store(store);
        self
    }

    pub fn team(&self) -> &Arc<crate::team::TeamDesk> {
        &self.team
    }

    /// 로그인돼 있을 때만 적어 둔 아이디로 커밋한다 — 토큰을 못 읽으면(다른 컴퓨터로 옮긴 설정) 앱 이름
    pub fn restore_github_user(&self) {
        if let Some(git) = &self.git {
            let user = self
                .team
                .signed_in()
                .then(|| self.team.saved_user())
                .flatten();
            git.set_user(user);
        }
    }

    /// 받기·보내기 한 번에 필요한 것 — blocking 스레드로 넘긴다. git 이 없으면 None
    pub fn sync_ctx(&self, vault: &Path) -> Option<crate::team::SyncCtx> {
        let board = self.board.clone();
        Some(crate::team::SyncCtx {
            git: Arc::clone(self.git.as_ref()?),
            git_lock: Arc::clone(&self.vault_git_lock),
            busy: Arc::new(move |dir: &Path| lock(&board.active).contains_key(dir)),
            team: Arc::clone(&self.team),
            vault: vault.to_path_buf(),
        })
    }

    /// 노트 쓰기 창구 — git 이 없으면 None
    pub fn notes(&self) -> Option<Arc<NoteDesk>> {
        self.chat.notes()
    }

    /// 카드를 대화 저장소와 메모리 대화에 함께 반영한다 — 지워진 대화에는 붙이지 않는다
    pub fn apply_card(&self, vault: &Path, conversation: &str, changes: &ChangeSet) -> bool {
        match self
            .chat
            .store()
            .apply_changes(vault, conversation, changes.clone())
        {
            Ok(true) => {
                self.chat.apply_changes(conversation, changes);
                true
            }
            Ok(false) => false,
            Err(err) => {
                crate::doki_warn!("could not save a change card: {err}");
                false
            }
        }
    }

    /// 앱이 노트를 쓰다 꺼졌으면 그 실행을 마무리하고 대화에 끊긴 카드를 붙인다(옛 판 `recoverNoteRuns`).
    /// 보관함을 열 때 부른다 — 다음 질문의 자동 저장보다 먼저, 반쯤 쓴 파일이 `save:` 로 섞이지 않게
    pub fn recover_notes(&self, vault: &Path) {
        let Some(desk) = self.notes() else {
            return;
        };
        for (conversation, changes) in desk.recover(vault) {
            if !self.apply_card(vault, &conversation, &changes) {
                continue;
            }
            self.emit(
                crate::events::CHAT_EVENT,
                serde_json::json!({
                    "conversationId": conversation,
                    "event": doki_chat::ChatEvent::Changes { changes },
                }),
            );
        }
    }

    pub fn with_folder_picker(
        mut self,
        pick: impl Fn() -> Option<PathBuf> + Send + Sync + 'static,
    ) -> Self {
        self.pick_folder = Box::new(pick);
        self
    }

    pub fn with_file_picker(
        mut self,
        pick: impl Fn() -> Option<Vec<PathBuf>> + Send + Sync + 'static,
    ) -> Self {
        self.pick_files = Box::new(pick);
        self
    }

    /// 휴지통 보내기를 갈아 끼운다 — 테스트 전용 주입구(앱은 OS 휴지통)
    pub fn with_trash(
        mut self,
        trash: impl Fn(&Path) -> Result<(), String> + Send + Sync + 'static,
    ) -> Self {
        self.trash_item = Box::new(trash);
        self
    }

    /// 항목을 휴지통으로 — 영구 삭제하지 않는다
    pub fn trash(&self, path: &Path) -> Result<(), String> {
        (self.trash_item)(path)
    }

    pub fn git(&self) -> Option<&Git> {
        self.git.as_deref()
    }

    pub fn pick_folder(&self) -> Option<PathBuf> {
        (self.pick_folder)()
    }

    pub fn pick_files(&self) -> Option<Vec<PathBuf>> {
        (self.pick_files)()
    }

    pub fn vault_git_lock(&self) -> MutexGuard<'_, ()> {
        self.vault_git_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// 지금 열린 보관함 폴더
    pub fn vault_dir(&self) -> Option<PathBuf> {
        self.vault
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|open| open.dir.clone())
    }

    /// 이 폴더를 열린 보관함으로 삼고 감시를 옮긴다 — 같은 폴더면 감시를 그대로 둔다
    pub fn attach_vault(&self, dir: &Path) {
        let mut slot = self.vault.lock().unwrap_or_else(PoisonError::into_inner);
        // 같은 폴더라도 감시가 죽었으면(폴더가 지워졌다 다시 생김) 새로 건다
        if slot
            .as_ref()
            .is_some_and(|open| open.dir == dir && open._watcher.is_alive())
        {
            return;
        }
        // 다른 보관함으로 옮긴다 — 옛 보관함의 위키화는 끊고 그 기록은 치운다(옛 판 cancelIngestForVaultSwitch)
        if let Some(old) = slot.as_ref().map(|open| open.dir.clone())
            && old != dir
        {
            self.cancel_ingest(&old);
            if let Err(err) = self.ingest_queue.clear(&old) {
                crate::doki_warn!("could not clear the ingest record: {err}");
            }
            // 옛 보관함의 채팅은 끝내고 그 세션을 끈다 — 실행은 시작 시점 보관함에 묶인다(옛 판 cancelChatsForVaultSwitch)
            self.chat.leave_vault(&old);
            self.chat_sessions.close_vault(&old);
            // 옛 보관함의 AI 점검·합치기 제안을 끊는다 — 옛 보관함 진행이 새 보관함 화면에 뜨지 않게
            self.lint.leave_vault(&old);
            // 고치던 선택 영역도 묶인 보관함 일이다
            self.inline.cancel(&old);
        }
        let emit = self.emit.clone();
        let on_error = self.emit.clone();
        let activity = Arc::clone(&self.board.active);
        let held = dir.to_path_buf();
        let watcher = doki_vault::watch_vault(
            dir,
            WatchOpts {
                debounce: WATCH_DEBOUNCE,
                on_change: Box::new(move |rels| {
                    emit(crate::events::WIKI_CHANGED, serde_json::json!(rels));
                }),
                // 볼트 폴더 삭제·이동·권한 — 상태를 다시 보라고 빈 묶음
                on_error: Box::new(move || {
                    on_error(crate::events::WIKI_CHANGED, serde_json::json!([]));
                }),
                // 위키화·확정·노트 쓰기 중 바뀐 파일은 그 일이 끝나고 알린다
                is_held: Box::new(move || lock(&activity).contains_key(&held)),
            },
        );
        *slot = Some(OpenVault {
            dir: dir.to_path_buf(),
            _watcher: watcher,
        });
        // 채팅 AI 의 launch 도구(doki-mcp)가 이 보관함 도구를 열어 달라고 보내는 통로
        self.launcher.listen(dir, self.cli_env());
    }

    pub fn settings(&self) -> &SettingsStore {
        &self.settings
    }

    pub fn settings_lock(&self) -> MutexGuard<'_, ()> {
        // 잠금은 데이터를 들지 않는다 — 다른 명령이 패닉했어도 이어서 쓴다
        self.settings_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub fn info(&self) -> &AppInfo {
        &self.info
    }

    pub fn emit(&self, event: &str, payload: impl Serialize) {
        match serde_json::to_value(payload) {
            Ok(value) => (self.emit)(event, value),
            Err(err) => crate::doki_warn!("event {event} payload: {err}"),
        }
    }

    pub fn boot(&self) -> BootState {
        let settings = {
            let _guard = self.settings_lock();
            self.settings.load()
        };
        BootState {
            theme: settings.theme(),
            language: settings.language(),
            vault_origin: vault_origin().to_string(),
            has_vault: settings.vault_dir().is_some_and(|dir| dir.is_dir()),
        }
    }

    /// 창을 만들 때 심는 스크립트 — 값은 JSON 으로만 넣는다(문자열 조립 없음)
    pub fn boot_script(&self) -> String {
        // enum 둘·문자열·bool 이라 직렬화는 실패하지 않는다
        let json = serde_json::to_string(&self.boot()).expect("BootState serializes");
        format!(
            "Object.defineProperty(window, '__DOKI_BOOT__', {{ value: Object.freeze({json}) }});"
        )
    }
}
