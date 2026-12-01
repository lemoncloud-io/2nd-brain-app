//! 시작 체크리스트·트리 배지·기본 줄기 되돌리기·새 창 열기(Electron 판 `vault-handlers.ts` getJourney·getVaultChanges·restoreVault·
//! openVaultInNewWindow). 판정은 doki-vault(journey·배지)·doki-github(되돌리기), 여기는 열린 보관함·알림·새 프로세스 띄우기만.
//! 거절은 종류로 돌려주고 문장은 화면이 사전으로 만든다. ui-hangul-ignore: 주석

use std::collections::BTreeMap;

use doki_github::sync::{RestoreOutcome, RestoreRefusal, restore_vault};
use doki_vault::{Journey, VaultFileChange, VaultKind, read_journey, vault_kind_of};
use serde::Serialize;
use specta::Type;
use tauri::State;

use crate::events;
use crate::state::AppState;

/// 열린 보관함 — 폴더가 사라졌으면(USB 를 뺐다) 없는 것과 같다
fn open_dir(state: &AppState) -> Option<std::path::PathBuf> {
    state.vault_dir().filter(|dir| dir.is_dir())
}

/// 첫 실행 체크리스트의 보관함 쪽 진행 — 읽기 중심 폴더에는 체크리스트가 없다(null)
#[tauri::command(async)]
#[specta::specta]
pub fn vault_get_journey(state: State<'_, AppState>) -> Option<Journey> {
    let dir = open_dir(&state)?;
    if vault_kind_of(&dir) != Some(VaultKind::Full) {
        return None;
    }
    Some(read_journey(state.git()?, &dir))
}

/// 트리 배지 — 화면이 `wikiChanged` 를 받을 때 같이 묻는다. 받기·저장 커밋과 같은 줄에 선다(병합 도중에 읽으면 반쯤 얹힌 것을 본다)
#[tauri::command(async)]
#[specta::specta]
pub fn vault_get_changes(state: State<'_, AppState>) -> BTreeMap<String, VaultFileChange> {
    let (Some(dir), Some(git)) = (open_dir(&state), state.git()) else {
        return BTreeMap::new();
    };
    let _line = state.vault_git_lock();
    doki_vault::vault_changes(git, &dir)
}

fn refused(reason: RestoreRefusal) -> RestoreOutcome {
    RestoreOutcome::Refused { reason }
}

/// 보관함 상태 되돌리기 — `confirmed` 가 아니면 무엇이 옮겨 가고 안 보이게 되는지 말만 하고 아무것도 바꾸지 않는다.
/// 되돌린 뒤에는 문서 목록이 새 줄기를 읽게 알리고 팀 최신도 받는다(기다리지 않는다)
#[tauri::command]
#[specta::specta]
pub async fn vault_restore(
    state: State<'_, AppState>,
    confirmed: bool,
) -> Result<RestoreOutcome, crate::CommandError> {
    let Some(dir) = open_dir(&state) else {
        return Ok(refused(RestoreRefusal::NoVault));
    };
    if vault_kind_of(&dir) != Some(VaultKind::Full) {
        return Ok(refused(RestoreRefusal::ReadOnlyFolder));
    }
    let Some(ctx) = state.sync_ctx(&dir) else {
        return Ok(refused(RestoreRefusal::GitMissing));
    };
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let _line = ctx
            .git_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        restore_vault(&ctx.git, &ctx.vault, confirmed, &|| (ctx.busy)(&ctx.vault))
    })
    .await
    .map_err(|err| {
        crate::doki_warn!("restore task failed: {err}");
        crate::CommandError::bare(crate::ErrorCode::SaveFailed)
    })?;
    if matches!(outcome, RestoreOutcome::Done { .. }) {
        // 문서 목록·리더가 새 줄기를 읽는다
        state.emit(events::WIKI_CHANGED, Vec::<String>::new());
        if let Some(ctx) = state.sync_ctx(&dir) {
            let emit = state.emitter();
            // 팀 최신 받기 — 기다리지 않는다. 결과는 받기 상태 알림으로 간다
            drop(tauri::async_runtime::spawn_blocking(move || {
                let announce = |sync: &doki_github::SyncState| {
                    if let Ok(value) = serde_json::to_value(sync) {
                        emit(events::SYNC_CHANGED, value);
                    }
                };
                let done = ctx.sync(None, &announce);
                announce(&done);
            }));
        }
    }
    Ok(outcome)
}

/// 새 창 열기 결과 — 취소와 성공 말고는 이유를 종류로 준다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum NewWindowOutcome {
    /// 폴더 고르기를 취소했다
    Cancelled,
    Opened,
    /// 폴더가 아니거나 없다 — 현재 창 열기와 같은 사유(빠진 항목과 고른 폴더)
    NotVault {
        dir: String,
        missing: Vec<String>,
    },
    /// 새 프로세스를 띄우지 못했다
    SpawnFailed {
        detail: String,
    },
}

/// 새 창으로 열기 — 고른 보관함을 새 창(새 프로세스)에 연다. 지금 창의 보관함·마지막 보관함은 그대로 둔다.
/// 보관함이 아닌 폴더는 현재 창 열기와 같은 사유로 거절한다(보관함으로 쓰기는 현재 창에서)
#[tauri::command(async)]
#[specta::specta]
pub fn vault_open_in_new_window(state: State<'_, AppState>) -> NewWindowOutcome {
    let Some(picked) = state.pick_folder() else {
        return NewWindowOutcome::Cancelled;
    };
    // 들어오는 표기는 하나로 — 최근 목록 키가 갈라지지 않게
    let dir = doki_settings::normalize_dir(&picked);
    if let Err(missing) = doki_vault::open_vault(&dir) {
        return NewWindowOutcome::NotVault {
            dir: dir.to_string_lossy().into_owned(),
            missing,
        };
    }
    if let Err(detail) = state.spawn_window(&dir) {
        return NewWindowOutcome::SpawnFailed { detail };
    }
    record_recent(&state, &dir);
    NewWindowOutcome::Opened
}

/// 최근 목록 맨 앞에만 더한다 — 마지막 보관함(지금 창이 다시 열 곳)은 그대로
fn record_recent(state: &AppState, dir: &std::path::Path) {
    let _guard = state.settings_lock();
    let written = state
        .settings()
        .update(|settings| settings.record_recent_vault_dir(dir));
    if let Err(err) = written {
        crate::doki_warn!("could not remember the new-window vault: {err}");
    }
}
