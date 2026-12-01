//! 앱 업데이트 명령(Electron 판 `ipc/update-handlers.ts` getUpdateState·checkUpdate·installUpdate).
//! 상태 기계는 `crate::update`, 여기는 얇은 배선. 결과는 `app:update-changed` 이벤트로 온다 — 확인 실패도 던지지 않고 상태로 남는다.
//! 문장은 화면이 사전으로 만든다. ui-hangul-ignore: 주석

use tauri::State;

use crate::state::AppState;
use crate::update::UpdateState;

#[tauri::command]
#[specta::specta]
pub fn update_get_state(state: State<'_, AppState>) -> UpdateState {
    state.update().state()
}

/// 새 버전을 확인하고 있으면 받아 둔다 — 끝나면 돌아온다(이미 확인 중이거나 받아 뒀으면 바로)
#[tauri::command(async)]
#[specta::specta]
pub fn update_check(state: State<'_, AppState>) {
    state.update().check();
}

/// 받아 둔 새 버전을 설치하고 다시 시작한다 — 시작했으면 true, 받아 둔 게 없거나 이미 시작했으면 false
#[tauri::command]
#[specta::specta]
pub fn update_install(state: State<'_, AppState>) -> bool {
    state.update().install()
}
