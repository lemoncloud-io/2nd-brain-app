//! 설정 명령 — Electron 판 `src/main/ipc/handlers.ts` 의 테마·언어·고급 표시·첫 질문 답 핸들러를 옮긴 것.
//! 저장한 뒤 실제로 저장된 값을 돌려준다. ui-hangul-ignore: 주석

use doki_settings::{ChatDefaults, ChatDefaultsPatch, Language, Settings, Theme, UiPrefs};
use tauri::State;

use crate::error::CommandError;
use crate::events;
use crate::state::AppState;

fn read(state: &AppState) -> Settings {
    state.load_settings()
}

fn update<T>(state: &AppState, change: impl FnOnce(&mut Settings) -> T) -> Result<T, CommandError> {
    state.update_settings(change)
}

#[tauri::command]
#[specta::specta]
pub fn settings_set_theme(state: State<'_, AppState>, theme: Theme) -> Result<Theme, CommandError> {
    update(&state, |s| s.set_theme(theme))?;
    Ok(theme)
}

#[tauri::command]
#[specta::specta]
pub fn settings_get_language(state: State<'_, AppState>) -> Language {
    read(&state).language()
}

/// 저장한 뒤 모든 창에 알린다 — 저장이 실패하면 알리지 않는다(저장값과 화면 언어가 어긋나지 않게)
#[tauri::command]
#[specta::specta]
pub fn settings_set_language(
    state: State<'_, AppState>,
    language: Language,
) -> Result<Language, CommandError> {
    update(&state, |s| s.set_language(language))?;
    state.emit(events::LANGUAGE_CHANGED, language);
    Ok(language)
}

#[tauri::command]
#[specta::specta]
pub fn settings_get_ui_prefs(state: State<'_, AppState>) -> UiPrefs {
    read(&state).ui_prefs()
}

#[tauri::command]
#[specta::specta]
pub fn settings_set_ui_prefs(
    state: State<'_, AppState>,
    prefs: UiPrefs,
) -> Result<UiPrefs, CommandError> {
    update(&state, |s| s.set_ui_prefs(prefs))?;
    Ok(prefs)
}

#[tauri::command]
#[specta::specta]
pub fn settings_get_onboarding_purpose(state: State<'_, AppState>) -> Option<String> {
    read(&state).onboarding_purpose()
}

/// 정규화해 저장하고 저장된 값을 돌려준다 — 빈 답은 지운다
#[tauri::command]
#[specta::specta]
pub fn settings_set_onboarding_purpose(
    state: State<'_, AppState>,
    text: String,
) -> Result<Option<String>, CommandError> {
    update(&state, |s| s.set_onboarding_purpose(&text))
}

#[tauri::command]
#[specta::specta]
pub fn settings_get_chat_defaults(state: State<'_, AppState>) -> ChatDefaults {
    read(&state).chat_defaults()
}

/// 보낸 칸만 저장된 값 위에 얹어 정규화해 저장하고 저장된 값을 돌려준다 — 모르는 모드는 물어보기다
#[tauri::command]
#[specta::specta]
pub fn settings_set_chat_defaults(
    state: State<'_, AppState>,
    patch: ChatDefaultsPatch,
) -> Result<ChatDefaults, CommandError> {
    update(&state, |s| s.update_chat_defaults(&patch))
}
