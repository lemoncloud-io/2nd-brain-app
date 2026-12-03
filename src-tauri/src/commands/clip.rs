//! 자료 넣기 명령 — 끌어다 놓은 파일·붙여 넣은 주소(Electron 판 `ipc/clip-handlers.ts`). 뼈대 있는 보관함에서만,
//! 위키화·확정·노트 쓰기 중이 아닐 때만 받는다. 받기·변환은 몇십 초 걸릴 수 있어 블로킹 스레드에서 돈다.
//! ui-hangul-ignore: 주석

use std::path::PathBuf;

use doki_clip::service::{ClipBusy, ClipOutcome, ClipRefusal, ClipTime, add_file, add_url};
use doki_vault::{EditLock, VaultKind, vault_kind_of};
use tauri::State;

use crate::error::CommandError;
use crate::state::AppState;

/// 자료를 담을 보관함 — 아니면 거절 사유(옛 판 `clipVaultDir`)
pub(crate) fn clip_vault(state: &AppState) -> Result<PathBuf, ClipRefusal> {
    let dir = state.vault_dir().ok_or(ClipRefusal::NoVault)?;
    if vault_kind_of(&dir) != Some(VaultKind::Full) {
        return Err(ClipRefusal::ReadOnlyFolder);
    }
    match state.activity_holder(&dir) {
        Some(EditLock::Ingest) => Err(ClipRefusal::Busy {
            activity: ClipBusy::Ingest,
        }),
        Some(EditLock::Finalize) => Err(ClipRefusal::Busy {
            activity: ClipBusy::Finalize,
        }),
        Some(EditLock::Note) => Err(ClipRefusal::Busy {
            activity: ClipBusy::Note,
        }),
        None => Ok(dir),
    }
}

async fn blocking(
    work: impl FnOnce() -> ClipOutcome + Send + 'static,
) -> Result<ClipOutcome, CommandError> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|err| {
            crate::doki_warn!("clip task failed: {err}");
            CommandError::bare(crate::error::ErrorCode::SaveFailed)
        })
}

#[tauri::command]
#[specta::specta]
pub async fn clip_file(
    state: State<'_, AppState>,
    path: String,
) -> Result<ClipOutcome, CommandError> {
    if path.is_empty() {
        return Ok(ClipOutcome::Refused {
            reason: ClipRefusal::NoFilePath,
        });
    }
    let vault = match clip_vault(&state) {
        Ok(dir) => dir,
        Err(reason) => return Ok(ClipOutcome::Refused { reason }),
    };
    blocking(move || add_file(&vault, &PathBuf::from(path), ClipTime::now())).await
}

/// 넣을 파일을 고르기 창으로 고른다 — 취소면 빈 목록(실패 아님). 경로는 여기서만 나온다: 웹뷰 파일 객체에는 경로가 없다
#[tauri::command(async)]
#[specta::specta]
pub fn clip_pick_files(state: State<'_, AppState>) -> Vec<String> {
    state
        .pick_files()
        .unwrap_or_default()
        .into_iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect()
}

#[tauri::command]
#[specta::specta]
pub async fn clip_url(
    state: State<'_, AppState>,
    url: String,
) -> Result<ClipOutcome, CommandError> {
    if url.is_empty() {
        return Ok(ClipOutcome::Refused {
            reason: ClipRefusal::NoUrl,
        });
    }
    let vault = match clip_vault(&state) {
        Ok(dir) => dir,
        Err(reason) => return Ok(ClipOutcome::Refused { reason }),
    };
    blocking(move || add_url(&vault, &url, ClipTime::now())).await
}
