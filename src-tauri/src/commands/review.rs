//! 승인 명령 — 지금 보관함의 위키화 작업 브랜치를 페이지 단위로 보여 주고, 확정하면 정리·검증·병합한다.
//! 방금 한 병합은 되돌릴 수 있다. 검토 항목(검증 결함·AI 점검 발견)은 보관함별로 모은다
//! (Electron 판 `ipc/review-handlers.ts`·`review-items-handlers.ts`). 실패는 종류로 돌려주고 문장은 렌더러 사전이 만든다.
//! 팀에 보내기(PR·올리기·팀 확인 닫기)는 GitHub 슬라이스가 확정·되돌리기 뒤에 얹는다. ui-hangul-ignore: 주석

use std::path::PathBuf;

use doki_git::Git;
use doki_ingest::prepare::today;
use doki_review::items::{ReviewItem, SweepPage};
use doki_review::{FinalizeOutcome, ListOutcome, ReviewFailure, UndoOutcome};
use doki_vault::{EditLock, VaultKind, vault_kind_of};
use tauri::State;

use crate::state::AppState;

/// 승인을 받을 수 있는 보관함 — 열려 있고, 자료 보관함(일반 폴더가 아님)이고, git 이 있다
fn full_vault(state: &AppState) -> Result<(PathBuf, &Git), ReviewFailure> {
    let vault = state.vault_dir().ok_or(ReviewFailure::NoVault)?;
    if vault_kind_of(&vault) != Some(VaultKind::Full) {
        return Err(ReviewFailure::ReadOnlyFolder);
    }
    let git = state.git().ok_or(ReviewFailure::GitMissing)?;
    Ok((vault, git))
}

/// 지금 있는 위키 페이지 — 검토 항목 정리에만 쓴다
fn sweep_pages(state: &AppState, vault: &std::path::Path) -> std::io::Result<Vec<SweepPage>> {
    Ok(doki_wiki::wiki_pages(state.pages(), vault)?
        .into_iter()
        .map(|p| SweepPage {
            rel: p.rel,
            slug: p.slug,
            title: p.title,
        })
        .collect())
}

/// 승인 목록 — 작업 브랜치가 아니면 `idle`(빈 상태)
#[tauri::command(async)]
#[specta::specta]
pub fn review_list(state: State<'_, AppState>) -> ListOutcome {
    let listed = full_vault(&state).and_then(|(vault, git)| doki_review::list_pages(git, &vault));
    match listed {
        Ok(listing) => ListOutcome::Ready { listing },
        Err(reason) => ListOutcome::Failed { reason },
    }
}

/// 거절할 페이지 경로를 받는다. 나머지는 승인이다. 확정은 git 을 여러 번 바꾼다 — 보관함 활동 칸을 잡아
/// 위키화·편집 저장·노트 쓰기와 겹치지 않게 한다
#[tauri::command(async)]
#[specta::specta]
pub fn review_finalize(state: State<'_, AppState>, rejected: Vec<String>) -> FinalizeOutcome {
    let (vault, git) = match full_vault(&state) {
        Ok(found) => found,
        Err(reason) => return FinalizeOutcome::Failed { reason },
    };
    let _activity = match state.begin_activity(&vault, EditLock::Finalize) {
        Ok(guard) => guard,
        Err(holder) => {
            return FinalizeOutcome::Failed {
                reason: ReviewFailure::Busy { holder },
            };
        }
    };
    let outcome = {
        let _git = state.vault_git_lock();
        doki_review::finalize(git, &vault, &rejected, &today())
    };
    // 병합을 막은 검증 결함은 검토 항목으로도 남긴다 — 기록이 실패해도 확정 결과는 돌려준다
    state.review_items().record_finalize(&vault, &outcome);
    outcome
}

/// 방금 병합한 작업 브랜치를 승인 대기로 되돌린다 — 병합 뒤 기본 브랜치에 커밋이 쌓였으면 거절
#[tauri::command(async)]
#[specta::specta]
pub fn review_undo_merge(state: State<'_, AppState>, branch: String) -> UndoOutcome {
    let (vault, git) = match full_vault(&state) {
        Ok(found) => found,
        Err(reason) => return UndoOutcome::Failed { reason },
    };
    // 되돌리기도 브랜치를 옮긴다 — 확정과 같은 활동으로 잡는다
    let _activity = match state.begin_activity(&vault, EditLock::Finalize) {
        Ok(guard) => guard,
        Err(holder) => {
            return UndoOutcome::Failed {
                reason: ReviewFailure::Busy { holder },
            };
        }
    };
    let _git = state.vault_git_lock();
    doki_review::undo_merge(git, &vault, &branch)
}

/// 검토 항목 — 무시하지 않은 것, 들어온 순. 보관함이 없으면 빈 목록
#[tauri::command(async)]
#[specta::specta]
pub fn review_items_list(state: State<'_, AppState>) -> Vec<ReviewItem> {
    let Some(vault) = state.vault_dir() else {
        return Vec::new();
    };
    state
        .review_items()
        .list(&vault, || sweep_pages(&state, &vault))
}

/// 무시한 검토 항목 — 되돌리기 목록에 쓴다
#[tauri::command(async)]
#[specta::specta]
pub fn review_items_list_dismissed(state: State<'_, AppState>) -> Vec<ReviewItem> {
    let Some(vault) = state.vault_dir() else {
        return Vec::new();
    };
    state
        .review_items()
        .list_dismissed(&vault, || sweep_pages(&state, &vault))
}

fn set_dismissed(state: &AppState, id: &str, dismissed: bool) -> bool {
    let Some(vault) = state.vault_dir() else {
        return false;
    };
    let items = state.review_items();
    let done = if dismissed {
        items.dismiss(&vault, id)
    } else {
        items.restore(&vault, id)
    };
    done.unwrap_or_else(|err| {
        crate::doki_warn!("could not save the review items: {err}");
        false
    })
}

/// 무시 — 보관함별로 저장돼 다시 켜도, 같은 발견이 다시 들어와도 유지된다
#[tauri::command(async)]
#[specta::specta]
pub fn review_items_dismiss(state: State<'_, AppState>, id: String) -> bool {
    set_dismissed(&state, &id, true)
}

/// 무시를 취소한다
#[tauri::command(async)]
#[specta::specta]
pub fn review_items_restore(state: State<'_, AppState>, id: String) -> bool {
    set_dismissed(&state, &id, false)
}
