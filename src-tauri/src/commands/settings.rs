//! 설정 명령 — Electron 판 `src/main/ipc/handlers.ts` 의 테마·언어·고급 표시·첫 질문 답 핸들러를 옮긴 것.
//! 저장한 뒤 실제로 저장된 값을 돌려준다. ui-hangul-ignore: 주석

use doki_settings::{Language, Settings, Theme, UiPrefs};
use tauri::State;

use crate::error::{CommandError, ErrorCode};
use crate::events;
use crate::state::AppState;

/// 읽기도 같은 잠금 아래 — 저장의 바꿔 넣기(rename)와 겹쳐 Windows 에서 공유 위반을 받지 않게
fn read(state: &AppState) -> Settings {
    let _guard = state.settings_lock();
    state.settings().load()
}

fn update<T>(state: &AppState, change: impl FnOnce(&mut Settings) -> T) -> Result<T, CommandError> {
    let _guard = state.settings_lock();
    state.settings().update(change).map_err(|err| {
        CommandError::new(
            ErrorCode::SettingsWrite,
            format!("{}: {err}", state.settings().file().display()),
        )
    })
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
