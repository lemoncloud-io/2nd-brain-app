use tauri::State;

use crate::state::{AppInfo, AppState};

#[tauri::command]
#[specta::specta]
pub fn app_get_info(state: State<'_, AppState>) -> AppInfo {
    state.info().clone()
}
