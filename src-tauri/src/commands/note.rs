//! 노트 쓰기 명령 — 변경 카드 되돌리기·고친 곳 검토·고친 곳 하나 되돌리기·"바뀐 곳"(Electron 판 `ipc/chat-handlers.ts` 의
//! undoNoteChange·changeReview·rejectChangeHunk·docChanges). 바뀐 카드는 대화 저장소와 메모리 대화에 같이 반영한다.
//! 실패는 종류로 돌려주고 문장은 렌더러 사전(`noteRun.*`)이 만든다. ui-hangul-ignore: 주석

use std::path::PathBuf;
use std::sync::Arc;

use doki_note::{
    ChangeSince, ChangesUnavailable, DocChanges, HunkRejectOutcome, HunkReview, NoteDesk,
    NoteRefusal, NoteUndoOutcome,
};
use tauri::State;

use crate::error::{CommandError, ErrorCode};
use crate::state::AppState;

/// 대화·실행 id 는 uuid 꼴(`[0-9a-f-]` 36자)만 — 기록 폴더 이름이 된다
fn valid_id(id: &str) -> bool {
    doki_note::store::valid_run_id(id)
}

fn desk_of(state: &AppState) -> Result<(Arc<NoteDesk>, PathBuf), CommandError> {
    let vault = state
        .vault_dir()
        .ok_or_else(|| CommandError::bare(ErrorCode::NoVault))?;
    let desk = state
        .notes()
        .ok_or_else(|| CommandError::bare(ErrorCode::GitMissing))?;
    Ok((desk, vault))
}

/// 카드를 통째로 되돌린다 — 기록이 지워졌으면 카드를 "기록 없음" 으로 바꾼다(잠시 막힌 것은 다시 누를 수 있게 그대로)
#[tauri::command]
#[specta::specta]
pub fn chat_undo_changes(
    state: State<'_, AppState>,
    conversation_id: String,
    change_id: String,
) -> Result<NoteUndoOutcome, CommandError> {
    let (desk, vault) = desk_of(&state)?;
    if !valid_id(&conversation_id) || !valid_id(&change_id) {
        return Ok(NoteUndoOutcome::Failed {
            reason: NoteRefusal::Gone,
        });
    }
    let outcome = desk.undo(&vault, &change_id, &conversation_id);
    match &outcome {
        NoteUndoOutcome::Done { changes } => {
            state.apply_card(&vault, &conversation_id, changes);
        }
        NoteUndoOutcome::Failed { .. } if !desk.has(&vault, &change_id) => {
            let card = state
                .chat()
                .store()
                .load(&vault, &conversation_id)
                .ok()
                .flatten()
                .and_then(|loaded| {
                    loaded
                        .messages
                        .into_iter()
                        .find_map(|m| m.changes.filter(|c| c.id == change_id))
                });
            if let Some(mut card) = card {
                card.pruned = Some(true);
                state.apply_card(&vault, &conversation_id, &card);
            }
        }
        NoteUndoOutcome::Failed { .. } => {}
    }
    Ok(outcome)
}

/// 파일 하나의 고친 곳 — 답이 쓴 그대로일 때만 나눈다
#[tauri::command]
#[specta::specta]
pub fn chat_review_change(
    state: State<'_, AppState>,
    conversation_id: String,
    change_id: String,
    rel: String,
) -> Result<HunkReview, CommandError> {
    let (desk, vault) = desk_of(&state)?;
    if !valid_id(&conversation_id) || !valid_id(&change_id) {
        return Ok(HunkReview::Unavailable {
            reason: NoteRefusal::Gone,
        });
    }
    Ok(desk.review(&vault, &change_id, &conversation_id, &rel))
}

/// 고친 곳 하나만 되돌린다 — `hash` 는 검토 때 본 내용, 그 사이 바뀌었으면 `moved`
#[tauri::command]
#[specta::specta]
pub fn chat_reject_hunk(
    state: State<'_, AppState>,
    conversation_id: String,
    change_id: String,
    rel: String,
    index: u32,
    hash: String,
) -> Result<HunkRejectOutcome, CommandError> {
    let (desk, vault) = desk_of(&state)?;
    if !valid_id(&conversation_id) || !valid_id(&change_id) {
        return Ok(HunkRejectOutcome::Failed {
            reason: NoteRefusal::Gone,
        });
    }
    let outcome = desk.reject_hunk(
        &vault,
        &change_id,
        &conversation_id,
        &rel,
        index as usize,
        &hash,
    );
    if let HunkRejectOutcome::Done { changes, .. } = &outcome {
        state.apply_card(&vault, &conversation_id, changes);
    }
    Ok(outcome)
}

/// 문서의 "바뀐 곳" — 이번 답·오늘 아침·어제 아침 기준
#[tauri::command]
#[specta::specta]
pub fn chat_doc_changes(
    state: State<'_, AppState>,
    rel: String,
    since: ChangeSince,
) -> Result<DocChanges, CommandError> {
    let (desk, vault) = desk_of(&state)?;
    if let ChangeSince::Change { id } = &since
        && !valid_id(id)
    {
        return Ok(DocChanges::Unavailable {
            reason: ChangesUnavailable::Failed,
        });
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    Ok(desk.doc_changes(&vault, &rel, &since, now))
}
