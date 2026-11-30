//! 보관함 미니앱 명령 — 목록과 창 열기(새 기능, Electron 판 없음). 서빙은 lib.rs 의 doki-app 프로토콜.
//! ui-hangul-ignore: 개발자 주석

use doki_miniapp::MiniAppEntry;
use tauri::State;

use crate::error::{CommandError, ErrorCode};
use crate::miniapp::{MiniAppWindow, app_url};
use crate::state::AppState;

/// 열린 보관함의 미니앱 — 보관함이 없으면 빈 목록. 고장 난 앱도 까닭과 함께 싣는다
#[tauri::command(async)]
#[specta::specta]
pub fn miniapp_list(state: State<'_, AppState>) -> Vec<MiniAppEntry> {
    state
        .vault_dir()
        .map(|vault| doki_miniapp::list(&vault))
        .unwrap_or_default()
}

/// 미니앱 창을 연다 — 이미 열려 있으면 앞으로
#[tauri::command(async)]
#[specta::specta]
pub fn miniapp_open(state: State<'_, AppState>, id: String) -> Result<(), CommandError> {
    let vault = state
        .vault_dir()
        .ok_or_else(|| CommandError::bare(ErrorCode::NoVault))?;
    let (manifest, _) = doki_miniapp::find(&vault, &id).map_err(|problem| {
        CommandError::new(ErrorCode::MiniAppMissing, format!("{id}: {problem:?}"))
    })?;
    let window = MiniAppWindow {
        url: app_url(&manifest.id, &manifest.entry),
        id: manifest.id,
        title: manifest.title,
    };
    state
        .open_miniapp_window(&window)
        .map_err(|err| CommandError::new(ErrorCode::MiniAppOpenFailed, err))
}
