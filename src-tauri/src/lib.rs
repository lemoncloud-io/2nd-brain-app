//! Doki Tauri 셸 — 렌더러 웹 빌드(`dist-web/`, dev 는 `pnpm dev:web`)를 창 하나에 띄운다.
//! 도메인 로직은 `crates/doki-*`, 여기 `commands/<domain>.rs` 는 얇은 `#[tauri::command]` + specta 등록만(플랜 Boundaries).
//! 명령 이름은 `<domain>_<verb>`. TS 바인딩(`src/shared/ipc/bindings.ts`)은 `specta_builder` 에서 생성한다 — `pnpm gen:bindings`.
//! ui-hangul-ignore: 주석

/// 앱 경고 한 줄 — 개발 터미널(stderr)과 진단 기록(main.log, 가림을 거친다)에 같이 남긴다
#[macro_export]
macro_rules! doki_warn {
    ($($arg:tt)*) => {{
        let message = format!($($arg)*);
        eprintln!("[doki] {message}");
        doki_diagnostics::log::log(doki_diagnostics::Level::Warn, "main", &message);
    }};
}

pub mod commands;
pub mod diag;
pub mod engine;
pub mod error;
pub mod inline;
pub mod launch;
pub mod launcher;
pub mod lint;
pub mod nav;
pub mod opener;
pub mod state;
pub mod team;
pub mod tool_window;
pub mod update;
pub mod web;
pub mod window;

use std::path::{Path, PathBuf};

use tauri::{Manager, Runtime, WebviewWindowBuilder};
use tauri_specta::{Builder, collect_commands};

pub use error::{CommandError, ErrorCode};
pub use state::{AppInfo, AppState, Platform};

/// main → 렌더러 푸시 이름 — Electron 판 `APP_CHANNELS` 이벤트 이름 그대로(어댑터 매핑 0)
pub mod events {
    pub const LANGUAGE_CHANGED: &str = "app:language-changed";
    /// 보관함 파일 변경(볼트 상대경로 묶음, 빈 묶음은 "전부 다시 보라")
    pub const WIKI_CHANGED: &str = "wiki:changed";
    /// 같은 변경 묶음을 종류와 함께 — `[{path, kind, isDir}]`. `WIKI_CHANGED` 직전에 같은 묶음으로 나간다
    pub const WIKI_CHANGES: &str = "wiki:changes";
    /// 엔진 CLI 설치기가 내는 최근 출력 한 줄
    pub const INSTALL_EVENT: &str = "engine:install-event";
    /// 위키화 진행 — doki-engine `EngineEvent`
    pub const INGEST_EVENT: &str = "ingest:event";
    /// 위키화·확정이 도는지(bool) — 보관함을 쓰는 일이 시작·끝날 때
    pub const ACTIVITY_CHANGED: &str = "activity:changed";
    /// 채팅 스트리밍 — `{conversationId, event}`
    pub const CHAT_EVENT: &str = "chat:event";
    /// 팀 변경 받기 상태 — doki-github `SyncState`
    pub const SYNC_CHANGED: &str = "vault:sync-changed";
    /// AI 점검 진행 — doki-engine `EngineEvent`
    pub const LINT_AI_EVENT: &str = "lint:ai-event";
    /// 앱 업데이트 상태 — `update::UpdateState`
    pub const UPDATE_CHANGED: &str = "app:update-changed";
    /// 저장 안 한 글 때문에 창 닫기·종료가 막혔다 — `{ action: "close" | "quit" }`
    pub const CLOSE_BLOCKED: &str = "app:close-blocked";
    /// 웹 탭 하나의 상태 — doki-web `WebState`
    pub const WEB_STATE: &str = "web:state";
    /// 웹 페이지가 새 창을 열려 했다 — 그 주소(문자열)
    pub const WEB_OPEN_REQUEST: &str = "web:open-request";
    /// 보관함 선언 도구 열기 단계(확인·실행·준비·실패) — `launcher::LaunchEvent`
    pub const LAUNCH_EVENT: &str = "launch:event";
}

/// 번들 git 폴더를 바꾸는 환경 변수 — 개발·시험용
pub const GIT_ROOT_ENV: &str = "DOKI_GIT_ROOT";

/// 보관함 뼈대 폴더를 바꾸는 환경 변수 — 개발·시험용(Electron 판 VAULT_SKELETON_DIR 자리)
pub const SKELETON_ENV: &str = "DOKI_VAULT_SKELETON";

/// 첫 실행 보관함을 둘 곳을 바꾸는 환경 변수 — 시험이 진짜 문서 폴더에 쓰지 않게(Electron 판 SECOND_BRAIN_VAULT_PARENT 자리)
pub const VAULT_PARENT_ENV: &str = "DOKI_VAULT_PARENT";

/// vault-kit 뼈대의 레포 안 자리 — 설치본 자리는 릴리스 슬라이스(s25)가 resources 로 싣는다
const SKELETON_REL: [&str; 4] = ["vault-kit", "projects", "doki-app", "vault-skeleton"];

/// 앱에 실린 보관함 뼈대 — 처음 있는 폴더
fn bundled_skeleton<R: Runtime>(app: &tauri::App<R>) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(dir) = std::env::var_os(SKELETON_ENV) {
        candidates.push(PathBuf::from(dir));
    }
    let under = |base: PathBuf| SKELETON_REL.iter().fold(base, |at, part| at.join(part));
    if let Ok(dir) = app.path().resource_dir() {
        candidates.push(under(dir.join("resources")));
    }
    if cfg!(debug_assertions) {
        candidates.push(under(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../resources"),
        ));
    }
    let found = candidates.into_iter().find(|dir| dir.is_dir());
    if found.is_none() {
        crate::doki_warn!("vault skeleton not found — creating and adopting vaults will fail");
    }
    found
}

/// 앱 데이터 폴더를 바꾸는 환경 변수 — 테스트가 앱마다 격리된 폴더를 쓴다(Electron 판 SECOND_BRAIN_USER_DATA 자리)
pub const USER_DATA_ENV: &str = "DOKI_USER_DATA";

/// 모든 명령 — invoke 처리와 TS 바인딩이 같은 목록을 본다
pub fn specta_builder<R: Runtime>() -> Builder<R> {
    Builder::<R>::new()
        .commands(collect_commands![
            commands::app::app_get_info,
            commands::app::app_set_editor_dirty,
            commands::settings::settings_set_theme,
            commands::settings::settings_get_language,
            commands::settings::settings_set_language,
            commands::settings::settings_get_ui_prefs,
            commands::settings::settings_set_ui_prefs,
            commands::settings::settings_get_onboarding_purpose,
            commands::settings::settings_set_onboarding_purpose,
            commands::settings::settings_get_chat_defaults,
            commands::settings::settings_set_chat_defaults,
            commands::vault::vault_get_status,
            commands::vault::vault_open,
            commands::vault::vault_open_recent,
            commands::vault::vault_list_tree,
            commands::vault_extras::vault_get_journey,
            commands::vault_extras::vault_get_changes,
            commands::vault_extras::vault_restore,
            commands::vault_extras::vault_open_in_new_window,
            commands::tree::vault_create_note,
            commands::tree::vault_create_folder,
            commands::tree::vault_rename_entry,
            commands::tree::vault_move_entry,
            commands::tree::vault_trash_entry,
            commands::open::open_external,
            commands::open::open_in_browser,
            commands::open::reveal_in_finder,
            commands::open::close_window,
            commands::update::update_get_state,
            commands::update::update_check,
            commands::update::update_install,
            commands::doc_extras::wiki_save_attachment,
            commands::doc_extras::wiki_list_templates,
            commands::doc_extras::wiki_checkbox_counts,
            commands::doc_extras::vault_read_base,
            commands::vault::wiki_read_page,
            commands::vault::wiki_write_page,
            commands::vault::vault_write_text,
            commands::vault::wiki_get_edit_lock,
            commands::vault::vault_create,
            commands::vault::vault_create_starter,
            commands::vault::vault_adopt,
            commands::vault::vault_adopt_preview,
            commands::vault::wiki_doc_history,
            commands::vault::wiki_doc_at,
            commands::wiki::wiki_list_pages,
            commands::wiki::vault_list_docs,
            commands::wiki::wiki_list_tags,
            commands::wiki::search_wiki,
            commands::wiki::wiki_list_graph_pages,
            commands::wiki::wiki_unlinked_mentions,
            commands::wiki::wiki_lint,
            commands::engine::engine_get_status,
            commands::engine::engine_get_settings,
            commands::engine::engine_set_settings,
            commands::engine::engine_start_login,
            commands::engine::engine_install,
            commands::engine::engine_logout,
            commands::engine::engine_list_models,
            commands::engine::usage_get_account,
            commands::ingest::ingest_start,
            commands::ingest::ingest_cancel,
            commands::ingest::ingest_queue,
            commands::review::review_list,
            commands::review::review_finalize,
            commands::review::review_undo_merge,
            commands::review::review_items_list,
            commands::review::review_items_dismiss,
            commands::review::review_items_list_dismissed,
            commands::review::review_items_restore,
            commands::chat::chat_ask,
            commands::chat::chat_stop,
            commands::chat::chat_skills,
            commands::chat::chat_compact,
            commands::chat::chat_regenerate,
            commands::chat::chat_answer_permission,
            commands::chat::chat_list,
            commands::chat::chat_load,
            commands::chat::chat_rename,
            commands::chat_extras::chat_inline_edit,
            commands::chat_extras::chat_inline_edit_cancel,
            commands::chat_extras::chat_save_to_wiki,
            commands::chat_extras::chat_save_answer,
            commands::chat::chat_remove,
            commands::clip::clip_file,
            commands::clip::clip_pick_files,
            commands::clip::clip_url,
            commands::mcp::mcp_connect,
            commands::mcp::mcp_disconnect,
            commands::mcp::mcp_connections,
            commands::mcp::mcp_get_servers,
            commands::mcp::mcp_set_servers,
            commands::mcp::mcp_probe_server,
            commands::team::github_auth_state,
            commands::team::github_auth_start,
            commands::team::github_auth_finish,
            commands::team::github_sign_out,
            commands::team::sync_vault,
            commands::team::get_sync_state,
            commands::team::share_edits,
            commands::team::read_conflict,
            commands::team::resolve_conflict,
            commands::team::get_remote,
            commands::team::connect_remote,
            commands::team::push_remote,
            commands::team::disconnect_remote,
            commands::team_repo::create_team_repo,
            commands::team_repo::invite_member,
            commands::team_repo::github_orgs,
            commands::team_repo::github_team_vaults,
            commands::team_repo::vault_import,
            commands::team_repo::vault_join_team,
            commands::lint::lint_ai_pages,
            commands::lint::lint_ai_run,
            commands::lint::lint_ai_cancel,
            commands::lint::merge_propose,
            commands::lint::merge_cancel,
            commands::lint::merge_apply,
            commands::lint::merge_undo,
            commands::note::chat_undo_changes,
            commands::note::chat_review_change,
            commands::note::chat_reject_hunk,
            commands::note::chat_doc_changes,
            commands::diagnostics::diagnostics_report_error,
            commands::diagnostics::diagnostics_open_logs_folder,
            commands::diagnostics::diagnostics_export,
            commands::diagnostics::diagnostics_get_state,
            commands::diagnostics::diagnostics_set_developer_mode,
            commands::diagnostics::diagnostics_open_devtools,
            commands::launch::launch_list,
            commands::launch::launch_open,
            commands::launch::launch_answer,
            commands::launch::launch_window,
            commands::pr_review::pr_review_list,
            commands::pr_review::pr_review_files,
            commands::web::web_ensure,
            commands::web::web_navigate,
            commands::web::web_set_bounds,
            commands::web::web_close,
            commands::web::web_back,
            commands::web::web_forward,
            commands::web::web_reload,
            commands::web::web_stop,
            commands::web::web_clip,
            commands::web::web_capture,
        ])
        // 명령 오류는 reject 로 온다(Throw) — 렌더러가 code 를 읽게 모양만 내보낸다
        .typ::<CommandError>()
        .typ::<state::BootState>()
        // 원샷·채팅 진행 이벤트 — 어댑터가 실패 종류를 사전 문구로 바꾼다(엔진을 쓰는 슬라이스가 채널로 싣는다)
        .typ::<doki_engine::EngineEvent>()
        // 채팅 진행 이벤트(`chat:event` 의 event) — 어댑터가 알림·실패 종류를 사전 문구로 바꾼다
        .typ::<doki_chat::ChatEvent>()
        // 보관함 변경 종류(`wiki:changes` 의 항목)
        .typ::<doki_vault::VaultChange>()
}

/// 앱 명령 처리기 — 도구 창·웹 탭에서 온 호출은 거절한다. 앱과 ipc 테스트가 같은 처리기를 쓴다
pub fn app_invoke_handler<R: Runtime>()
-> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static {
    let builder = specta_builder::<R>();
    // 처리기 타입이 builder 를 빌린 꼴로 잡혀 있다 — 'static 상자로 옮겨 builder 를 놓는다
    let inner: Box<dyn Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync> =
        Box::new(builder.invoke_handler());
    tool_window::guard(inner)
}

/// 커밋된 바인딩 파일 자리
pub fn bindings_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/shared/ipc/bindings.ts")
}

/// TS 바인딩을 `path` 에 쓴다 — `pnpm gen:bindings` 와 최신 검사 테스트가 같은 함수를 부른다
pub fn export_bindings(path: &Path) -> Result<(), specta_typescript::Error> {
    specta_builder::<tauri::Wry>().export(
        specta_typescript::Typescript::default()
            .header("// Generated by `pnpm gen:bindings` from src-tauri — do not edit."),
        path,
    )
}

/// 시험·특수 설치가 MCP 서버 실행 파일 자리를 갈아 끼우는 환경 변수
const MCP_SERVER_ENV: &str = "DOKI_MCP_SERVER";

/// 앱에 실린 보관함 MCP 서버 — 앱 실행 파일 옆(Tauri externalBin·cargo 빌드 폴더 모두)
fn bundled_mcp_server() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(path) = std::env::var_os(MCP_SERVER_ENV) {
        candidates.push(PathBuf::from(path));
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        candidates.push(dir.join(doki_mcp::register::SERVER_FILE));
    }
    let found = candidates.into_iter().find(|path| path.is_file());
    if found.is_none() {
        crate::doki_warn!("the vault MCP server is not bundled — Claude cannot be connected");
    }
    found
}

/// 앱에 실린 git — 못 찾으면 None(사용자 PC git 으로 떨어지지 않는다). 설치본 자리는 릴리스 슬라이스(s25)가 싣는다
fn bundled_git<R: Runtime>(app: &tauri::App<R>) -> Option<doki_git::Git> {
    let target = doki_git::host_target();
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(dir) = std::env::var_os(GIT_ROOT_ENV) {
        candidates.push(PathBuf::from(dir));
    }
    if let Ok(dir) = app.path().resource_dir() {
        candidates.push(dir.join("resources").join("git").join(target));
    }
    if cfg!(debug_assertions) {
        candidates.push(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("resources")
                .join("git")
                .join(target),
        );
    }
    for root in &candidates {
        if let Ok(runtime) = doki_git::GitRuntime::from_root(root) {
            match doki_git::Git::new(runtime, std::env::vars().collect()) {
                Ok(git) => return Some(git),
                Err(err) => crate::doki_warn!("bundled git at {}: {err}", root.display()),
            }
        }
    }
    crate::doki_warn!("bundled git not found in {candidates:?}");
    None
}

/// OS 창(폴더 고르기·저장·확인) — macOS 는 main 스레드에서만 띄울 수 있다. 명령 스레드는 답할 때까지 기다린다
/// (명령은 async 라 main 스레드가 아니다). tauri-plugin-dialog 2.6 은 Tauri 2.13 과 gtk 버전이 갈라져
/// 함께 묶이지 않는다 — rfd 를 직접 쓴다
fn on_main<R: Runtime, T: Send + 'static>(
    app: &tauri::AppHandle<R>,
    what: &str,
    task: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    let shown = app.run_on_main_thread(move || {
        let _ = tx.send(task());
    });
    if let Err(err) = shown {
        crate::doki_warn!("could not show the {what}: {err}");
        return None;
    }
    rx.recv().ok()
}

fn pick_folder_on_main<R: Runtime>(app: &tauri::AppHandle<R>) -> Option<PathBuf> {
    on_main(app, "folder picker", || {
        rfd::FileDialog::new().pick_folder()
    })
    .flatten()
}

/// 넣을 파일 고르기 창 — 넣을 수 있는 종류만 보인다(거절 문구와 같은 목록)
fn pick_files_on_main<R: Runtime>(app: &tauri::AppHandle<R>) -> Option<Vec<PathBuf>> {
    on_main(app, "file picker", || {
        let exts: Vec<&str> = doki_clip::service::CLIP_FILE_TYPES
            .iter()
            .map(|ext| ext.trim_start_matches('.'))
            .collect();
        rfd::FileDialog::new().add_filter("", &exts).pick_files()
    })
    .flatten()
}

/// 진단 정보 저장 창 — 받은 파일 폴더에서 시작한다
fn save_zip_on_main<R: Runtime>(
    app: &tauri::AppHandle<R>,
    text: &diag::SaveText,
) -> Option<PathBuf> {
    let start = app.path().download_dir().ok();
    let (title, name) = (text.title.clone(), text.file_name.clone());
    on_main(app, "save dialog", move || {
        let mut dialog = rfd::FileDialog::new()
            .set_title(&title)
            .set_file_name(&name)
            .add_filter("zip", &["zip"]);
        if let Some(dir) = start {
            dialog = dialog.set_directory(dir);
        }
        dialog.save_file()
    })
    .flatten()
}

/// 경고 확인 창 — 켜기 단추를 골랐을 때만 true
fn confirm_on_main<R: Runtime>(app: &tauri::AppHandle<R>, text: &diag::ConfirmText) -> bool {
    let text = text.clone();
    on_main(app, "confirm dialog", move || {
        let answer = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Warning)
            .set_title(&text.title)
            .set_description(&text.detail)
            .set_buttons(rfd::MessageButtons::OkCancelCustom(
                text.confirm.clone(),
                text.cancel.clone(),
            ))
            .show();
        match answer {
            rfd::MessageDialogResult::Ok | rfd::MessageDialogResult::Yes => true,
            rfd::MessageDialogResult::Custom(label) => label == text.confirm,
            _ => false,
        }
    })
    .unwrap_or(false)
}

/// 렌더러가 보낸 창 닫기 — 끝나는 중이면 앱을 끝내고, 아니면 앱 창에 닫기를 요청한다
/// (macOS 는 닫기 요청을 위 CloseRequested 가 숨기기로 바꾼다)
fn close_app_window<R: Runtime>(app: &tauri::AppHandle<R>, action: commands::open::CloseAction) {
    match action {
        commands::open::CloseAction::Quit => app.exit(0),
        commands::open::CloseAction::Close => {
            if let Some(window) = window::app_window(app)
                && let Err(err) = window.close()
            {
                crate::doki_warn!("close window: {err}");
            }
        }
    }
}

/// 앱 창의 개발자 도구 — 개발 빌드에만 있다(배포본에 넣으면 누구나 오른쪽 클릭으로 연다)
fn open_devtools<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<(), String> {
    let window = window::app_webview(app).ok_or("the app window is gone")?;
    #[cfg(debug_assertions)]
    {
        window.open_devtools();
        Ok(())
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = window;
        Err("developer tools are not built into this release".into())
    }
}

/// 도구 창 — 이미 있으면 앞으로(지난번과 다른 주소를 달라고 했을 때만 그리로 옮긴다 — 같은 주소면 도구 안에서 옮겨 간 자리를 둔다).
/// 창 안 이동은 처음 연 출처만, 그 밖 http(s)·새 창은 기본 브라우저로
fn open_tool_window<R: Runtime>(
    app: &tauri::AppHandle<R>,
    asked: &std::sync::Mutex<std::collections::HashMap<String, String>>,
    url: &str,
    title: &str,
) -> Result<(), String> {
    let target: tauri::Url = url.parse().map_err(|err| format!("{err}"))?;
    let label =
        tool_window::window_label(&target).ok_or_else(|| format!("not a local tool url: {url}"))?;
    // 지난번 주소를 바꿔 넣고 곧바로 놓는다 — 창 호출 동안 잠그지 않는다
    let previous = asked
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(label.clone(), url.to_string());
    if let Some(open) = app.get_webview_window(&label) {
        if previous.as_deref() != Some(url) {
            open.navigate(target).map_err(|err| err.to_string())?;
        }
        for step in [open.unminimize(), open.show(), open.set_focus()] {
            step.map_err(|err| err.to_string())?;
        }
        return Ok(());
    }
    let home = target.clone();
    tauri::WebviewWindowBuilder::new(app, &label, tauri::WebviewUrl::External(target))
        .title(title)
        .inner_size(1280.0, 860.0)
        .on_navigation(move |to| {
            let inside = tool_window::stays_inside(to, &home);
            if !inside {
                leave_for_browser(to);
            }
            inside
        })
        .on_new_window(|to, _| {
            leave_for_browser(&to);
            tauri::webview::NewWindowResponse::Deny
        })
        .build()
        .map(|_| ())
        .map_err(|err| err.to_string())
}

/// 도구 창 밖 주소 — http(s)·mailto 면 기본 브라우저로, 그 밖은 버린다
fn leave_for_browser(to: &tauri::Url) {
    let Some(url) = opener::openable_url(to.as_str()) else {
        crate::doki_warn!("tool window refused to leave for {to}");
        return;
    };
    if let Err(err) = opener::open_in_os(&opener::OpenRequest::Url(url)) {
        crate::doki_warn!("tool window could not hand {to} to the browser: {err}");
    }
}

/// 진단 기록을 앱 전체에 건다 — 크레이트의 경고·패닉도 같은 파일로 간다
fn install_logger(state: &AppState) {
    let logger = doki_diagnostics::install(std::sync::Arc::clone(state.diag().logger()));
    doki_diagnostics::remember_secrets(doki_diagnostics::mcp_secret_values(
        state.load_settings().mcp_servers_raw(),
    ));
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        doki_diagnostics::log::log(
            doki_diagnostics::Level::Fatal,
            "main",
            &format!("panic: {info}"),
        );
        previous(info);
    }));
    logger.info(
        "main",
        &format!(
            "start Doki {} · {} {} · {} · {}",
            state.info().version,
            std::env::consts::OS,
            std::env::consts::ARCH,
            state.info().runtime_version,
            if cfg!(debug_assertions) {
                "dev"
            } else {
                "packaged"
            }
        ),
    );
    if state.diag().developer_mode() {
        logger.info("main", "developer mode on");
    }
}

/// `vault://` 요청 하나 — 열린 보관함에서 찾는다. 응답 본문은 doki-vault `serve` 가 정하고,
/// 누가 물었는지는 여기서 본다: 앱 창(`nav::APP_WEBVIEW`)이 아니면 403, CORS 는 앱 화면 출처에만 그 출처로 연다
/// (렌더러는 앱 주소에서 다른 출처로 묻는다 — 헤더가 없으면 403·404 도 "Load failed" 로만 보인다)
pub fn vault_response(
    vaults: &[PathBuf],
    webview: &str,
    dev_url: Option<&tauri::Url>,
    request: &tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    let uri = request.uri();
    let served = if webview == nav::APP_WEBVIEW {
        let range = request
            .headers()
            .get(tauri::http::header::RANGE)
            .and_then(|v| v.to_str().ok());
        let query = uri.query().unwrap_or("");
        if query
            .split('&')
            .any(|pair| pair.split('=').next() == Some("preview"))
        {
            doki_clip::preview::serve_preview_first(vaults, uri.path())
        } else {
            doki_vault::serve_first(vaults, uri.path(), query, range)
        }
    } else {
        crate::doki_warn!("refused vault request from webview {webview}");
        doki_vault::Served {
            status: 403,
            headers: vec![("Content-Type", "text/plain; charset=utf-8".into())],
            body: b"forbidden".to_vec(),
        }
    };
    let mut response = tauri::http::Response::builder().status(served.status);
    for (name, value) in &served.headers {
        response = response.header(*name, value);
    }
    let origin = request
        .headers()
        .get(tauri::http::header::ORIGIN)
        .and_then(|v| v.to_str().ok());
    if let Some(origin) = origin.filter(|o| nav::is_app_origin(o, dev_url)) {
        response = response
            .header("Access-Control-Allow-Origin", origin)
            .header("Vary", "Origin");
    }
    response.body(served.body).unwrap_or_else(|err| {
        crate::doki_warn!("vault response for {uri}: {err}");
        tauri::http::Response::builder()
            .status(500)
            .body(Vec::new())
            .unwrap_or_default()
    })
}

/// 명령·상태·main 창까지 붙인 앱 — `run` 과 실 webview 스모크(examples/real_ipc_smoke.rs)가 같이 쓴다
pub fn app_builder() -> tauri::Builder<tauri::Wry> {
    tauri::Builder::default()
        .invoke_handler(app_invoke_handler::<tauri::Wry>())
        // 업데이트는 명령으로만 쓴다 — 플러그인의 JS 명령 권한은 capabilities 에 주지 않는다
        .plugin(tauri_plugin_updater::Builder::new().build())
        // 보관함 파일 — 그림·소리·영상·글자. 읽기는 다른 스레드에서(큰 파일이 main 을 세우지 않게)
        .register_asynchronous_uri_scheme_protocol("vault", |ctx, request, responder| {
            let handle = ctx.app_handle().clone();
            let webview = ctx.webview_label().to_string();
            std::thread::spawn(move || {
                let vaults: Vec<PathBuf> =
                    handle.state::<AppState>().vault_dir().into_iter().collect();
                let dev_url = if tauri::is_dev() {
                    handle.config().build.dev_url.clone()
                } else {
                    None
                };
                responder.respond(vault_response(
                    &vaults,
                    &webview,
                    dev_url.as_ref(),
                    &request,
                ));
            });
        })
        .setup(|app| {
            let dir = match std::env::var_os(USER_DATA_ENV) {
                Some(dir) => PathBuf::from(dir),
                None => app.path().app_data_dir()?,
            };
            let handle = app.handle().clone();
            let picker = app.handle().clone();
            let file_picker = app.handle().clone();
            let (saver, asker, badge, tools) = (
                app.handle().clone(),
                app.handle().clone(),
                app.handle().clone(),
                app.handle().clone(),
            );
            let git = bundled_git(app);
            let closer = app.handle().clone();
            let tool_windows = app.handle().clone();
            let asked = std::sync::Mutex::default();
            let state = AppState::new(
                doki_settings::SettingsStore::new(dir),
                AppInfo::current(&app.package_info().version.to_string()),
                move |event, payload| {
                    use tauri::Emitter;
                    if let Err(err) = handle.emit(event, payload) {
                        crate::doki_warn!("emit {event} failed: {err}");
                    }
                },
            )
            .with_git(git)
            .with_folder_picker(move || pick_folder_on_main(&picker))
            .with_file_picker(move || pick_files_on_main(&file_picker))
            .with_save_picker(move |text| save_zip_on_main(&saver, text))
            .with_confirm(move |text| confirm_on_main(&asker, text))
            .with_devtools(move || open_devtools(&tools))
            .with_window_closer(move |action| close_app_window(&closer, action))
            .with_tool_window(move |url, title| open_tool_window(&tool_windows, &asked, url, title))
            .with_badge(move |count| {
                if let Some(window) = window::app_window(&badge)
                    && let Err(err) = window.set_badge_count(count.map(i64::from))
                {
                    crate::doki_warn!("dock badge: {err}");
                }
            })
            .with_updater(updater_port(app))
            .with_web(
                std::sync::Arc::new(web::TauriWebPort::new(app.handle().clone())),
                std::sync::Arc::new(std::time::Instant::now),
            )
            .with_skeleton(bundled_skeleton(app))
            .with_mcp_server(bundled_mcp_server())
            .with_vault_parent(
                std::env::var_os(VAULT_PARENT_ENV)
                    .map(PathBuf::from)
                    .or_else(|| app.path().document_dir().ok()),
            );
            // GitHub 토큰은 OS 키체인 — 평문 파일로는 두지 않는다
            #[cfg(any(target_os = "macos", windows))]
            let state = state
                .with_token_store(std::sync::Arc::new(doki_github::KeychainStore::new("doki")));
            install_logger(&state);
            commands::vault::resume_launched(&state, launch::vault_arg(std::env::args_os()));
            state.refresh_mcp_launcher();
            // 첫 페인트 전에 테마·언어를 안다 — Electron 판 부팅 인자(--theme=·--second-brain-lang=) 자리
            let boot = state.boot_script();
            app.manage(state);
            let config = app
                .config()
                .app
                .windows
                .iter()
                .find(|w| w.label == "main")
                .cloned()
                .ok_or("tauri.conf.json has no main window")?;
            let dev_url = if tauri::is_dev() {
                app.config().build.dev_url.clone()
            } else {
                None
            };
            let reloaded = app.handle().clone();
            let main_window = WebviewWindowBuilder::from_config(app.handle(), &config)?
                .initialization_script(boot)
                // 웹 탭(자식 webview)이 붙은 창은 앱 webview 가 창 크기를 스스로 따라가야 한다
                .auto_resize()
                // 앱 화면이 (다시) 불러와지면 탭 상태가 사라진다 — 남은 웹 탭은 고아라 치운다(옛 판 did-start-navigation)
                .on_page_load(move |_webview, payload| {
                    if payload.event() == tauri::webview::PageLoadEvent::Started
                        && let Some(state) = reloaded.try_state::<AppState>()
                    {
                        // main 스레드에서 making 잠금을 기다리면, 잠금을 쥔 채 main 을 기다리는 view 만들기와 교착한다
                        let tabs = state.web_handle();
                        std::thread::spawn(move || tabs.close_all());
                    }
                })
                // 링크가 앱 창을 외부 페이지로 바꾸지 못한다(Electron will-navigate 차단과 같다)
                .on_navigation(move |url| {
                    let ok = nav::is_app_url(url, dev_url.as_ref());
                    if !ok {
                        crate::doki_warn!("blocked navigation of the app window to {url}");
                    }
                    ok
                })
                // 새 창은 열지 않는다. openExternal 과 같은 판정(http·https·mailto)을 통과한 주소는 기본 브라우저로 넘긴다
                .on_new_window({
                    let opener = app.handle().clone();
                    move |url, _features| {
                        if opener::is_openable_url(url.as_str()) {
                            let state = opener.state::<AppState>();
                            if let Err(err) =
                                state.open_elsewhere(opener::OpenRequest::Url(url.to_string()))
                            {
                                crate::doki_warn!("open new-window link failed: {err}");
                            }
                        } else {
                            crate::doki_warn!("blocked new window for {url}");
                        }
                        tauri::webview::NewWindowResponse::Deny
                    }
                })
                .build()?;
            #[cfg(target_os = "macos")]
            app.set_menu(window::app_menu(app.handle())?)?;
            // macOS 는 닫기 = 숨기기 — 탭·채팅·쓰던 글을 그대로 두고, 보관함 감시·진행 작업·팀 살펴보기도 그대로 돈다.
            // ⌘Q 로 끝나는 중이면 닫는다
            let closing = window::app_window(app.handle()).ok_or("the app window was not built")?;
            let asked = app.handle().clone();
            main_window.on_window_event(move |event| {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    match asked.state::<AppState>().close_verdict() {
                        state::CloseVerdict::Allow => {}
                        state::CloseVerdict::Hide => {
                            api.prevent_close();
                            window::hide(&closing);
                        }
                        state::CloseVerdict::Block => api.prevent_close(),
                    }
                }
            });
            watch_team(app.handle());
            watch_updates(app.handle());
            Ok(())
        })
}

/// 켜진 앱이면 tauri-plugin-updater 포트 — 설치본은 `AUTO_UPDATE` 상수만, 개발 실행은 주소 환경 변수가 있을 때만
fn updater_port<R: Runtime>(
    app: &tauri::App<R>,
) -> Option<std::sync::Arc<dyn update::UpdaterPort>> {
    let feed = update::feed_from_env(|key| std::env::var(key).ok());
    match update::update_mode(update::AUTO_UPDATE, !cfg!(debug_assertions), feed) {
        update::UpdateMode::Off => None,
        update::UpdateMode::On { feed } => {
            let port = update::TauriUpdater::new(app.handle().clone());
            let port = match feed {
                Some(feed) => match port.with_feed(&feed) {
                    Ok(port) => port,
                    Err(err) => {
                        crate::doki_warn!("update feed address is not valid: {err}");
                        return None;
                    }
                },
                None => port,
            };
            Some(std::sync::Arc::new(port))
        }
    }
}

/// 켜진 앱이면 시작 조금 뒤 한 번, 그 뒤 주기마다 새 버전을 확인한다 — 주소를 덮은 개발 실행은 바로 본다
fn watch_updates<R: Runtime>(handle: &tauri::AppHandle<R>) {
    let state = handle.state::<AppState>();
    if !state.update().is_on() {
        return;
    }
    let first = if update::feed_from_env(|key| std::env::var(key).ok()).is_some() {
        std::time::Duration::ZERO
    } else {
        update::FIRST_CHECK
    };
    let desk = state.update().clone();
    std::thread::spawn(move || {
        std::thread::sleep(first);
        loop {
            desk.check();
            std::thread::sleep(update::CHECK_EVERY);
        }
    });
}

/// 앱이 열려 있는 동안 팀을 살펴보는 간격
const LOOK_EVERY: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// 팀 살펴보기 한 번 — 받지 않고 가져와 수만 센다(창이 앞에 올 때·10분마다)
fn look_for_team<R: Runtime>(handle: &tauri::AppHandle<R>) {
    let state = handle.state::<AppState>();
    let Some(vault) = state.vault_dir() else {
        return;
    };
    let Some(ctx) = state.sync_ctx(&vault) else {
        return;
    };
    let handle = handle.clone();
    std::thread::spawn(move || {
        if let Some(sync) = ctx.look() {
            let state = handle.state::<AppState>();
            if state.vault_dir().as_ref() == Some(&vault) {
                state.emit(events::SYNC_CHANGED, &sync);
            }
        }
    });
}

/// 앱 시작 때 한 번 받고, 그 뒤엔 살펴보기만 한다 — 창이 앞에 오면 바로, 아니면 10분마다
fn watch_team<R: Runtime>(handle: &tauri::AppHandle<R>) {
    let start = handle.clone();
    std::thread::spawn(move || {
        let state = start.state::<AppState>();
        // 키체인 읽기는 승인 창을 띄울 수 있다 — 창 띄우기를 막지 않게 여기서, 첫 받기 전에
        state.restore_github_user();
        if let Some(vault) = state.vault_dir()
            && let Some(ctx) = state.sync_ctx(&vault)
        {
            let sync = ctx.sync(None, &|running| state.emit(events::SYNC_CHANGED, running));
            if state.vault_dir().as_ref() == Some(&vault) {
                state.emit(events::SYNC_CHANGED, &sync);
            }
        }
        loop {
            std::thread::sleep(LOOK_EVERY);
            look_for_team(&start);
        }
    });
    if let Some(window) = window::app_window(handle) {
        let focus = handle.clone();
        window.on_window_event(move |event| {
            if let tauri::WindowEvent::Focused(true) = event {
                look_for_team(&focus);
            }
        });
    }
}

pub fn run() {
    app_builder()
        .build(tauri::generate_context!())
        .expect("failed to build the Doki app")
        .run(|app, event| {
            // 종료가 시작되면 그 뒤 창 닫기는 숨기지 않는다
            if let tauri::RunEvent::ExitRequested { api, code, .. } = &event {
                let state = app.state::<AppState>();
                if state.quit_prevented(*code) {
                    // 저장 안 한 글 — 렌더러가 묻고, 버리기를 고르면 close_window 가 종료를 잇는다
                    api.prevent_exit();
                } else if code.is_some() {
                    state.quit_started();
                }
            }
            // Dock 아이콘을 누르면 닫아 숨긴 창을 그대로 꺼낸다
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                window::show(app);
            }
            // 설치기를 남겨 두면 주인 없는 curl·powershell 이 계속 돈다
            if let tauri::RunEvent::Exit = event {
                let state = app.state::<AppState>();
                state.installer().cancel_all();
                // 초안 엔진의 프로세스 그룹이 앱 종료 뒤에 남지 않게 — 어느 보관함 일인지 묻지 않고 끊는다
                state.cancel_all_ingests();
                // 켜 둔 채팅 AI 프로그램(과 그 MCP 손주)이 앱 뒤에 남지 않게
                state.chat().cancel_all();
                state.chat_sessions().close_all();
                // 채팅에서 연 보관함 도구(뷰어 서버 등)도 앱과 함께 끝난다
                state.launcher().stop_all();
            }
        });
}
