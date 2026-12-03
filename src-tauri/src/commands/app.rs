use tauri::State;

use crate::state::{AppInfo, AppState};

#[tauri::command]
#[specta::specta]
pub fn app_get_info(state: State<'_, AppState>) -> AppInfo {
    state.info().clone()
}

/// 렌더러가 저장 안 한 글이 있는지 알린다 — 있으면 창 닫기·종료가 막히고 `app:close-blocked` 로 묻는다
#[tauri::command]
#[specta::specta]
pub fn app_set_editor_dirty(state: State<'_, AppState>, dirty: bool) {
    state.set_editor_dirty(dirty);
}
