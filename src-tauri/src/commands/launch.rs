//! 보관함 선언 도구 명령 — 목록(입력칸 매칭)·열기(단추)·확인 답. 흐름은 `crate::launcher`.
//! ui-hangul-ignore: 개발자 주석

use tauri::State;

use crate::error::{CommandError, ErrorCode};
use crate::launcher::{LaunchItem, LaunchOrigin};
use crate::state::AppState;

/// 열린 보관함이 선언한 도구 — 없으면 빈 목록
#[tauri::command(async)]
#[specta::specta]
pub fn launch_list(state: State<'_, AppState>) -> Vec<LaunchItem> {
    state
        .vault_dir()
        .map(|vault| crate::launcher::list(&vault))
        .unwrap_or_default()
}

/// 입력칸 "열기" 단추 — 곧바로 돌아오고 단계는 `launch:event` 로 흐른다
#[tauri::command(async)]
#[specta::specta]
pub fn launch_open(
    state: State<'_, AppState>,
    id: String,
    path: Option<String>,
) -> Result<(), CommandError> {
    let vault = state
        .vault_dir()
        .ok_or_else(|| CommandError::bare(ErrorCode::NoVault))?;
    let launcher = state.launcher();
    let env = state.cli_env();
    tauri::async_runtime::spawn(async move {
        launcher
            .open(
                &vault,
                &env,
                &id,
                path.as_deref(),
                LaunchOrigin::Button,
                None,
            )
            .await;
    });
    Ok(())
}

/// 확인 대화상자의 답 — 기다리는 요청이 없으면 false
#[tauri::command]
#[specta::specta]
pub fn launch_answer(state: State<'_, AppState>, request_id: u32, allow: bool) -> bool {
    state.launcher().answer(request_id, allow)
}
