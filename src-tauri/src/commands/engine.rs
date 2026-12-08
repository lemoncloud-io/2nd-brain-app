//! 엔진 CLI 명령 — 상태·설정·로그인·설치·로그아웃·계정 사용량(Electron 판 `ipc/handlers.ts`).
//! 무엇을 돌릴지는 main 이 설정과 정본 표로 정한다 — 렌더러에서 명령·경로를 받지 않는다. ui-hangul-ignore: 주석

use std::sync::Arc;

use doki_cli::EngineKind;
use doki_cli::EngineStatus;
use doki_cli::claude::{logout_claude, start_claude_login};
use doki_cli::codex::{logout_codex, start_codex_login};
use doki_cli::install::{InstallOptions, InstallResult};
use doki_cli::usage::AccountUsage;
use doki_settings::{EngineSettings, EngineSettingsInput};
use tauri::State;

use crate::engine::{engine_status, missing_error};
use crate::error::{CommandError, ErrorCode};
use crate::events;
use crate::state::AppState;

/// 설정에서 고른 엔진 CLI 의 설치·로그인 상태 — 탭 게이트가 쓴다
#[tauri::command]
#[specta::specta]
pub async fn engine_get_status(state: State<'_, AppState>) -> Result<EngineStatus, CommandError> {
    Ok(engine_status(&state).await)
}

#[tauri::command]
#[specta::specta]
pub fn engine_get_settings(state: State<'_, AppState>) -> EngineSettings {
    state.load_settings().engine_settings()
}

/// 정규화해 저장하고 저장된 값을 돌려준다 — 쓸 수 없는 모델 이름은 빠진다
#[tauri::command]
#[specta::specta]
pub fn engine_set_settings(
    state: State<'_, AppState>,
    settings: EngineSettingsInput,
) -> Result<EngineSettings, CommandError> {
    state.update_settings(|s| s.set_engine_settings(&settings))
}

/// 고른 엔진이 쓸 수 있는 모델 — pi·opencode 는 CLI 목록 + 이 PC 의 ollama 모델(`ollama/<이름>`).
/// Claude·Codex 는 빈 목록(별명은 화면이 안다). 상태 확인과 같은 캐시를 쓰고, `fresh` 면 CLI 에게 다시 묻는다(터미널에서 로그인한 뒤)
#[tauri::command]
#[specta::specta]
pub async fn engine_list_models(
    state: State<'_, AppState>,
    fresh: Option<bool>,
) -> Result<Vec<String>, CommandError> {
    let status = engine_status(&state).await;
    if let Some(err) = missing_error(&status.cli) {
        return Err(err);
    }
    if !status.engine.lists_models() {
        return Ok(Vec::new());
    }
    let path = status.cli.path().unwrap_or_default().to_string();
    if fresh == Some(true) {
        state.models().forget(status.engine, &path);
    }
    state
        .models()
        .models(status.engine, &path, &state.cli_env())
        .await
        .map_err(|err| CommandError::new(ErrorCode::ModelsFailed, err))
}

/// 고른 엔진의 브라우저 로그인을 띄운다 — 끝났는지는 화면이 상태를 다시 물어 안다
#[tauri::command]
#[specta::specta]
pub async fn engine_start_login(state: State<'_, AppState>) -> Result<(), CommandError> {
    let status = engine_status(&state).await;
    if let Some(err) = missing_error(&status.cli) {
        return Err(err);
    }
    let path = status.cli.path().unwrap_or_default().to_string();
    let env = state.cli_env();
    let started = match status.engine {
        EngineKind::Claude => start_claude_login(&path, &env),
        EngineKind::Codex => start_codex_login(&path, &env),
        // provider 를 골라 로그인한다 — 화면이 터미널 명령을 안내하고 앱은 띄우지 않는다
        EngineKind::Pi | EngineKind::Opencode => {
            return Err(CommandError::new(
                ErrorCode::LoginFailed,
                format!("{} signs in from a terminal", status.engine.name()),
            ));
        }
    };
    started.map_err(|err| CommandError::new(ErrorCode::LoginFailed, err))?;
    // 로그인을 띄운 CLI 를 다음에 맨 먼저 찾는다
    if status.engine == EngineKind::Claude {
        state.update_settings(|s| s.set_claude_path(&path))?;
    }
    Ok(())
}

/// 고른 엔진의 CLI 를 설치한다 — 끝날 때까지 기다린다. 진행 줄은 `engine:install-event`
#[tauri::command]
#[specta::specta]
pub async fn engine_install(state: State<'_, AppState>) -> Result<InstallResult, CommandError> {
    let engine = state.load_settings().engine_settings().engine;
    let mut options = InstallOptions::new(
        state.cli_env(),
        state.settings().dir().join("installed-cli"),
    );
    options.command = state.install_command(engine);
    let emitter = state.emitter();
    options.on_line = Arc::new(move |line| emitter(events::INSTALL_EVENT, serde_json::json!(line)));
    Ok(state.installer().install(engine, options).await)
}

/// 이 컴퓨터에서 로그인만 끊는다 — 보관함·위키는 건드리지 않는다. 끝난 상태를 그대로 돌려준다
#[tauri::command]
#[specta::specta]
pub async fn engine_logout(state: State<'_, AppState>) -> Result<EngineStatus, CommandError> {
    let status = engine_status(&state).await;
    if let Some(err) = missing_error(&status.cli) {
        return Err(err);
    }
    let path = status.cli.path().unwrap_or_default().to_string();
    let env = state.cli_env();
    let done = match status.engine {
        EngineKind::Claude => logout_claude(&path, &env).await,
        EngineKind::Codex => logout_codex(&path, &env).await,
        EngineKind::Pi | EngineKind::Opencode => Err(format!(
            "{} signs out from a terminal",
            status.engine.name()
        )),
    };
    done.map_err(|err| CommandError::new(ErrorCode::LogoutFailed, err))?;
    Ok(engine_status(&state).await)
}

/// 계정의 남은 여유 — 나가는 것은 비율과 리셋 시각뿐이다(토큰은 이 선을 넘지 않는다)
#[tauri::command]
#[specta::specta]
pub async fn usage_get_account(
    state: State<'_, AppState>,
    fresh: Option<bool>,
) -> Result<AccountUsage, CommandError> {
    Ok(state.usage().read(fresh == Some(true)).await)
}
