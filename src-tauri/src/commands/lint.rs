//! AI 점검·같은 내용 합치기 명령(Electron 판 `ipc/wiki-handlers.ts` lint:*·merge:*).
//! 점검·제안은 엔진을 lint 프로필(보관함 읽기 전용)로 무거운 작업 칸에서 띄운다 — 버튼을 눌렀을 때만 돈다.
//! 받기·되돌리기는 노트 쓰기와 같은 활동 칸에서 보관함 git 잠금을 쥐고 커밋한다. ui-hangul-ignore: 주석

use std::sync::Arc;

use doki_engine::EngineEvent;
use doki_engine::oneshot::Job;
use doki_lint::{
    LINT_PAGE_LIMIT, LintAnswer, LintUnparsed, MergeAnswer, MergeApplyInput, MergeFailure,
    MergeProposal, SemanticLintResult, apply_merge, lint_pages, lint_prompt, merge_prompt,
    read_merge_pair, record_lint_result, undo_merge,
};
use doki_vault::EditLock;
use doki_wiki::list_wiki;
use serde::Serialize;
use specta::Type;
use tauri::State;

use crate::engine::{EngineRun, create_engine, engine_cli_of, engine_status};
use crate::error::CommandError;
use crate::events;
use crate::state::AppState;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case", tag = "status")]
pub enum MergeProposeOutcome {
    Proposed { proposal: MergeProposal },
    Failed { reason: MergeFailure },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case", tag = "status")]
pub enum MergeApplyOutcome {
    Merged { commit: String, edited: u32 },
    Failed { reason: MergeFailure },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case", tag = "status")]
pub enum MergeUndoOutcome {
    Undone,
    Failed { reason: MergeFailure },
}

fn git_missing() -> MergeFailure {
    MergeFailure::Failed {
        detail: "the bundled git is missing".into(),
        unrestored: Vec::new(),
    }
}

/// 화면이 "약 N페이지를 점검합니다" 로 쓰는 값 — 실제로 보내는 수와 같다
#[tauri::command(async)]
#[specta::specta]
pub fn lint_ai_pages(state: State<'_, AppState>) -> u32 {
    let Some(vault) = state.vault_dir() else {
        return 0;
    };
    list_wiki(state.pages(), &vault).map_or(0, |pages| pages.len().min(LINT_PAGE_LIMIT) as u32)
}

/// AI 점검 한 번 — 진행은 `lint:ai-event` 로, 발견은 점검 탭 검토 항목에도 쌓는다(기록이 실패해도 결과는 돌려준다)
#[tauri::command]
#[specta::specta]
pub async fn lint_ai_run(state: State<'_, AppState>) -> Result<SemanticLintResult, CommandError> {
    let unparsed = |reason| Ok(SemanticLintResult::Unparsed { reason });
    let Some(vault) = state.vault_dir() else {
        return unparsed(LintUnparsed::NoVault);
    };
    let state_ref: &AppState = &state;
    let cli = match engine_cli_of(&engine_status(state_ref).await) {
        Ok(cli) => cli,
        Err(err) => {
            return unparsed(LintUnparsed::Cli {
                code: err.code_name(),
                detail: err.detail,
            });
        }
    };
    let Some(_heavy) = state.lint().claim_heavy() else {
        return unparsed(LintUnparsed::Busy);
    };
    let pages = match lint_pages(state.pages(), &vault) {
        Ok(pages) => pages,
        Err(err) => {
            return unparsed(LintUnparsed::Error {
                message: err.to_string(),
            });
        }
    };
    let engine = Arc::new(create_engine(state_ref, EngineRun::Lint, &cli));
    state.lint().start_ai(&vault, &engine);
    let job = Job {
        vault_dir: vault.clone(),
        prompt: lint_prompt(&pages),
    };
    let mut answer = LintAnswer::default();
    let mut emit = |event: EngineEvent| {
        answer.push(&event);
        state_ref.emit(events::LINT_AI_EVENT, event);
    };
    engine.run(&job, &mut emit).await;
    state.lint().end_ai(&engine);
    let titles: Vec<String> = pages.into_iter().map(|p| p.title).collect();
    let result = answer.finish(&titles);
    record_lint_result(state.review_items(), &vault, &result);
    Ok(result)
}

/// 점검 중인 보관함 일만 끊는다 — 보관함 없는 창은 아무것도 끊지 않는다
#[tauri::command]
#[specta::specta]
pub fn lint_ai_cancel(state: State<'_, AppState>) {
    if let Some(vault) = state.vault_dir() {
        state.lint().cancel_ai(&vault);
    }
}

/// 합치기 제안 — 두 페이지를 읽어 남길 쪽을 고르고 엔진이 합친 본문을 받는다. 파일은 쓰지 않는다
#[tauri::command]
#[specta::specta]
pub async fn merge_propose(
    state: State<'_, AppState>,
    rel_a: String,
    rel_b: String,
) -> Result<MergeProposeOutcome, CommandError> {
    let Some(vault) = state.vault_dir() else {
        return Ok(MergeProposeOutcome::Failed {
            reason: MergeFailure::NoVault,
        });
    };
    let Some(run) = state.lint().begin_merge(&vault) else {
        return Ok(MergeProposeOutcome::Failed {
            reason: MergeFailure::OtherVault,
        });
    };
    let state_ref: &AppState = &state;
    let proposed = async {
        let git = state_ref.git().ok_or_else(git_missing)?;
        let draft = read_merge_pair(git, &vault, &rel_a, &rel_b)?;
        let cli =
            engine_cli_of(&engine_status(state_ref).await).map_err(|err| MergeFailure::Cli {
                code: err.code_name(),
                detail: err.detail,
            })?;
        let _heavy = state_ref.lint().claim_heavy().ok_or(MergeFailure::Busy)?;
        if run.is_canceled() {
            return Err(MergeFailure::Stopped);
        }
        let engine = Arc::new(create_engine(state_ref, EngineRun::Lint, &cli));
        run.set_engine(Arc::clone(&engine));
        let job = Job {
            vault_dir: vault.clone(),
            prompt: merge_prompt(
                &draft.keep.title,
                &draft.keep.text,
                &draft.drop.title,
                &draft.drop.text,
            ),
        };
        let mut answer = MergeAnswer::default();
        engine.run(&job, &mut |event| answer.push(&event)).await;
        let body = answer.finish()?;
        Ok(MergeProposal::new(draft, body))
    }
    .await;
    state.lint().end_merge(&run);
    Ok(match proposed {
        Ok(proposal) => MergeProposeOutcome::Proposed { proposal },
        Err(reason) => MergeProposeOutcome::Failed { reason },
    })
}

/// 제안 중인 보관함 일만 끊는다
#[tauri::command]
#[specta::specta]
pub fn merge_cancel(state: State<'_, AppState>) {
    if let Some(vault) = state.vault_dir() {
        state.lint().cancel_merge(&vault);
    }
}

/// 제안을 받는다 — `edit: merge …` 커밋 하나
#[tauri::command(async)]
#[specta::specta]
pub fn merge_apply(state: State<'_, AppState>, input: MergeApplyInput) -> MergeApplyOutcome {
    let failed = |reason| MergeApplyOutcome::Failed { reason };
    let Some(vault) = state.vault_dir() else {
        return failed(MergeFailure::NoVault);
    };
    let Some(git) = state.git() else {
        return failed(git_missing());
    };
    let _activity = match state.begin_activity(&vault, EditLock::Note) {
        Ok(guard) => guard,
        Err(holder) => return failed(MergeFailure::Locked { holder }),
    };
    let _git = state.vault_git_lock();
    match apply_merge(git, &vault, &input) {
        Ok(applied) => MergeApplyOutcome::Merged {
            commit: applied.commit,
            edited: applied.edited,
        },
        Err(reason) => failed(reason),
    }
}

/// 방금 합친 것을 되돌린다 — 그 커밋이 아직 맨 위일 때만
#[tauri::command(async)]
#[specta::specta]
pub fn merge_undo(state: State<'_, AppState>, commit: String) -> MergeUndoOutcome {
    let failed = |reason| MergeUndoOutcome::Failed { reason };
    let Some(vault) = state.vault_dir() else {
        return failed(MergeFailure::NoVault);
    };
    let Some(git) = state.git() else {
        return failed(git_missing());
    };
    let _activity = match state.begin_activity(&vault, EditLock::Note) {
        Ok(guard) => guard,
        Err(holder) => return failed(MergeFailure::Locked { holder }),
    };
    let _git = state.vault_git_lock();
    match undo_merge(git, &vault, &commit) {
        Ok(_) => MergeUndoOutcome::Undone,
        Err(reason) => failed(reason),
    }
}
