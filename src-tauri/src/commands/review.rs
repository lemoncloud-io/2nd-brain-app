//! 승인 명령 — 지금 보관함의 위키화 작업 브랜치를 페이지 단위로 보여 주고, 확정하면 정리·검증·병합한다.
//! 방금 한 병합은 되돌릴 수 있다. 검토 항목(검증 결함·AI 점검 발견)은 보관함별로 모은다
//! (Electron 판 `ipc/review-handlers.ts`·`review-items-handlers.ts`). 실패는 종류로 돌려주고 문장은 렌더러 사전이 만든다.
//! 확정해 병합하면 잠금을 푼 뒤 GitHub 에 보내고(혼자 저장소는 올리기, 팀은 확인 요청), 되돌리기는 팀 확인 요청을 먼저 닫는다
//! (Electron 판 `review/team-share.ts`). ui-hangul-ignore: 주석

use std::path::{Path, PathBuf};

use doki_git::Git;
use doki_github::remote::read_remote;
use doki_github::share::ShareFailure;
use doki_github::user::fetch_github_user;
use doki_github::{
    ApprovedShare, GithubFailure, LivePublishDeps, PushFailure, TeamReview, close_pull_request,
    delete_remote_branch, publish_approved, read_team_review, unshare,
};
use doki_ingest::prepare::today;
use doki_review::items::{ReviewItem, SweepPage};
use doki_review::{FinalizeOutcome, ListOutcome, ReviewFailure, UndoOutcome};
use doki_vault::{EditLock, VaultKind, vault_kind_of};
use serde::Serialize;
use tauri::State;

use crate::commands::team::publish;
use crate::events;
use crate::state::AppState;

/// 확정 결과 — 병합했으면 GitHub 쪽 결과를 얹는다(doki-review 는 GitHub 을 모른다).
/// GitHub 실패는 승인을 되돌리지 않고 사유만 싣는다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(
    tag = "status",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum FinalizeResult {
    /// rejected = 거절한 페이지의 slug
    Merged {
        branch: String,
        rejected: Vec<String>,
        team_review: Option<TeamReview>,
        share_error: Option<ShareFailure>,
        /// 혼자 쓰는 내 저장소에 기본 줄기를 올렸으면 그 웹 주소
        published: Option<String>,
        publish_error: Option<PushFailure>,
    },
    /// 병합 전 검증이 막았다 — 결함 원문(영어)
    VerifyFailed {
        defects: Vec<String>,
    },
    Failed {
        reason: ReviewFailure,
    },
}

impl FinalizeResult {
    fn of(outcome: FinalizeOutcome, shared: ApprovedShare) -> Self {
        match outcome {
            FinalizeOutcome::Merged { branch, rejected } => Self::Merged {
                branch,
                rejected,
                team_review: shared.team_review,
                share_error: shared.share_error,
                published: shared.published,
                publish_error: shared.publish_error,
            },
            FinalizeOutcome::VerifyFailed { defects } => Self::VerifyFailed { defects },
            FinalizeOutcome::Failed { reason } => Self::Failed { reason },
        }
    }
}

/// 되돌리기 결과 — 팀 확인 요청을 닫지 못하면 로컬도 되돌리지 않는다(close-failed)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(
    tag = "status",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum UndoResult {
    Undone { branch: String },
    Failed { reason: ReviewFailure },
    CloseFailed { reason: GithubFailure },
}

impl From<UndoOutcome> for UndoResult {
    fn from(outcome: UndoOutcome) -> Self {
        match outcome {
            UndoOutcome::Undone { branch } => Self::Undone { branch },
            UndoOutcome::Failed { reason } => Self::Failed { reason },
        }
    }
}

/// 받기 상태를 다시 세어 화면에 알린다
fn refresh_sync(state: &AppState, vault: &Path) {
    if let Some(ctx) = state.sync_ctx(vault) {
        publish(state, &vault.to_path_buf(), &ctx.recount());
    }
}

/// 병합한 승인을 GitHub 에 보낸다 — 팀 저장소가 없으면 아무것도 하지 않는다
fn publish_merged(state: &AppState, vault: &Path, git: &Git, branch: &str) -> ApprovedShare {
    if read_remote(git, vault).is_none() {
        return ApprovedShare::default();
    }
    let Some(ctx) = state.sync_ctx(vault) else {
        return ApprovedShare::default();
    };
    let team = state.team();
    let endpoints = team.auth.endpoints();
    let token = team.auth.token();
    let login = team
        .saved_user()
        .or_else(|| fetch_github_user(endpoints, token.as_deref()))
        .map(|user| user.login);
    let emit = state.emitter();
    let sync = || {
        ctx.sync(None, &|running| {
            if let Ok(value) = serde_json::to_value(running) {
                emit(events::SYNC_CHANGED, value);
            }
        })
    };
    let deps = LivePublishDeps {
        git,
        vault,
        endpoints,
        token: token.clone(),
        login,
        visibility: &team.visibility,
        sync: &sync,
    };
    let shared = publish_approved(git, vault, branch, &deps);
    refresh_sync(state, vault);
    shared
}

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
pub fn review_finalize(state: State<'_, AppState>, rejected: Vec<String>) -> FinalizeResult {
    let (vault, git) = match full_vault(&state) {
        Ok(found) => found,
        Err(reason) => return FinalizeResult::Failed { reason },
    };
    let outcome = {
        let _activity = match state.begin_activity(&vault, EditLock::Finalize) {
            Ok(guard) => guard,
            Err(holder) => {
                return FinalizeResult::Failed {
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
    };
    // 잠금을 푼 뒤에 보낸다 — 혼자 쓰는 저장소는 올리기 전에 받는데, 잠금 안에서 받으면 바쁨으로 건너뛴다
    let shared = match &outcome {
        FinalizeOutcome::Merged { branch, .. } => publish_merged(&state, &vault, git, branch),
        _ => ApprovedShare::default(),
    };
    FinalizeResult::of(outcome, shared)
}

/// 방금 병합한 작업 브랜치를 승인 대기로 되돌린다 — 병합 뒤 기본 브랜치에 커밋이 쌓였으면 거절.
/// 팀이 확인 중이면 그 요청부터 닫는다 — 닫지 못하면 로컬도 되돌리지 않는다(둘이 어긋나면 더 헷갈린다)
#[tauri::command(async)]
#[specta::specta]
pub fn review_undo_merge(state: State<'_, AppState>, branch: String) -> UndoResult {
    let (vault, git) = match full_vault(&state) {
        Ok(found) => found,
        Err(reason) => return UndoResult::Failed { reason },
    };
    // 되돌리기도 브랜치를 옮긴다 — 확정과 같은 활동으로 잡는다
    let _activity = match state.begin_activity(&vault, EditLock::Finalize) {
        Ok(guard) => guard,
        Err(holder) => {
            return UndoResult::Failed {
                reason: ReviewFailure::Busy { holder },
            };
        }
    };
    // 로컬 되돌리기가 거절될 상태면 요청을 닫지 않는다 — 닫은 뒤 거절되면 팀 쪽만 거둬져 다시 보낼 길이 없다
    let ready = {
        let _git = state.vault_git_lock();
        doki_review::can_undo_merge(git, &vault, &branch)
    };
    if let Err(reason) = ready {
        return UndoResult::Failed { reason };
    }
    let team = state.team();
    let token = team.auth.token();
    let close = |url: &str, number: u64| {
        close_pull_request(team.auth.endpoints(), token.as_deref(), url, number)
    };
    // 원격 작업 브랜치는 팀 확인 요청으로 보낸 것만 있다 — 혼자 저장소는 기본 줄기만 올린다
    let sent_to_team = read_team_review(&vault, &branch).is_some();
    if let Err(reason) = unshare(git, &vault, &branch, &close) {
        return UndoResult::CloseFailed { reason };
    }
    let outcome = {
        let _git = state.vault_git_lock();
        doki_review::undo_merge(git, &vault, &branch)
    };
    // 원격의 작업 브랜치는 로컬 되돌리기가 끝난 뒤에 치운다 — 거절되면 팀 쪽만 지워져 다시 보낼 길이 없어진다
    if matches!(outcome, UndoOutcome::Undone { .. })
        && sent_to_team
        && read_remote(git, &vault).is_some()
        && let Err(err) = delete_remote_branch(git, &vault, &branch)
    {
        crate::doki_warn!("could not delete the remote work branch: {err:?}");
    }
    refresh_sync(&state, &vault);
    outcome.into()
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
