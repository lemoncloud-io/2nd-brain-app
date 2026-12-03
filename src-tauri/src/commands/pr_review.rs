//! PR 리뷰 보기 명령 — 열린 보관함의 팀 저장소에서 확인 요청 목록과 한 요청의 바뀐 줄을 읽는다(새 기능, Electron 판 없음).
//! 앱 GitHub 로그인 토큰만 쓴다. 로그인 전이면 요청을 보내지 않고 바로 need-login. HTTP 는 blocking 스레드에서.
//! ui-hangul-ignore: 주석

use doki_github::{
    GithubFailure, PullFiles, PullSummary, Repo, list_pulls, pull_files, remote, repo_from_url,
};
use serde::Serialize;
use tauri::State;

use crate::error::{CommandError, ErrorCode};
use crate::state::AppState;

/// 읽지 못한 까닭 — 문장은 렌더러 사전(prReview.*·githubMain.*)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PrRefusal {
    NoVault,
    /// 보관함이 GitHub 팀 저장소에 이어져 있지 않다
    NotLinked,
    BadNumber,
    Github {
        failure: GithubFailure,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PrListReply {
    Ready {
        repo: String,
        pulls: Vec<PullSummary>,
    },
    Refused {
        reason: PrRefusal,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PrFilesReply {
    Ready { pull: PullFiles },
    Refused { reason: PrRefusal },
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, CommandError> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|err| {
            crate::doki_warn!("pr review task failed: {err}");
            CommandError::bare(ErrorCode::SaveFailed)
        })
}

/// 열린 보관함의 팀 저장소 — 못 찾으면 거절 까닭
fn team_repo(state: &AppState) -> Result<Result<Repo, PrRefusal>, CommandError> {
    let Some(vault) = state.vault_dir() else {
        return Ok(Err(PrRefusal::NoVault));
    };
    let git = state
        .git()
        .ok_or_else(|| CommandError::bare(ErrorCode::GitMissing))?;
    Ok(remote::read_remote(git, &vault)
        .and_then(|r| repo_from_url(&r.url))
        .ok_or(PrRefusal::NotLinked))
}

#[tauri::command(async)]
#[specta::specta]
pub async fn pr_review_list(state: State<'_, AppState>) -> Result<PrListReply, CommandError> {
    let repo = match team_repo(&state)? {
        Ok(repo) => repo,
        Err(reason) => return Ok(PrListReply::Refused { reason }),
    };
    let endpoints = state.team().auth.endpoints().clone();
    let token = state.team().auth.token();
    blocking(
        move || match list_pulls(&endpoints, token.as_deref(), &repo) {
            Ok(pulls) => PrListReply::Ready {
                repo: format!("{}/{}", repo.owner, repo.repo),
                pulls,
            },
            Err(failure) => PrListReply::Refused {
                reason: PrRefusal::Github { failure },
            },
        },
    )
    .await
}

#[tauri::command(async)]
#[specta::specta]
pub async fn pr_review_files(
    state: State<'_, AppState>,
    number: u32,
) -> Result<PrFilesReply, CommandError> {
    if number == 0 {
        return Ok(PrFilesReply::Refused {
            reason: PrRefusal::BadNumber,
        });
    }
    let repo = match team_repo(&state)? {
        Ok(repo) => repo,
        Err(reason) => return Ok(PrFilesReply::Refused { reason }),
    };
    let endpoints = state.team().auth.endpoints().clone();
    let token = state.team().auth.token();
    blocking(
        move || match pull_files(&endpoints, token.as_deref(), &repo, number) {
            Ok(pull) => PrFilesReply::Ready { pull },
            Err(failure) => PrFilesReply::Refused {
                reason: PrRefusal::Github { failure },
            },
        },
    )
    .await
}
