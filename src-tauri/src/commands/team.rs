//! 팀 저장소 명령 — GitHub 로그인(device flow)·팀 변경 받기·충돌 고르기·내 수정 보내기·연결·올리기
//! (Electron 판 `ipc/github-handlers.ts`·`ipc/sync-handlers.ts`·`vault-handlers.ts` 의 remote:*). 토큰은 화면에 보내지 않는다.
//! 실패는 종류로 돌려주고 문장은 렌더러 사전이 만든다. 긴 git·HTTP 는 blocking 스레드에서 돈다.
//! ui-hangul-ignore: 주석

use std::path::PathBuf;
use std::sync::Arc;

use doki_github::sync::{ConflictFailure, conflict_sides, resolve_conflict as finish_pick};
use doki_github::user::fetch_github_user;
use doki_github::{
    AuthFailure, ConflictPick, ConflictSides, PushFailure, RemoteStatus, SyncState,
    github_clone_url, remote,
};
use doki_vault::{VaultKind, vault_kind_of};
use serde::Serialize;
use tauri::State;

use crate::error::{CommandError, ErrorCode};
use crate::events;
use crate::state::AppState;
use crate::team::{ShareRefusal, SyncCtx};

pub(crate) fn blocking_failed(err: tauri::Error) -> CommandError {
    crate::doki_warn!("team task failed: {err}");
    CommandError::bare(ErrorCode::SaveFailed)
}

pub(crate) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, CommandError> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(blocking_failed)
}

pub(crate) fn ctx_of(state: &AppState) -> Result<SyncCtx, CommandError> {
    let vault = state
        .vault_dir()
        .ok_or_else(|| CommandError::bare(ErrorCode::NoVault))?;
    state
        .sync_ctx(&vault)
        .ok_or_else(|| CommandError::bare(ErrorCode::GitMissing))
}

/// 그 보관함이 아직 열려 있을 때만 화면에 보낸다 — 받는 사이 다른 보관함으로 옮겼으면 옛 수를 보내지 않는다
pub(crate) fn publish(state: &AppState, vault: &PathBuf, sync: &SyncState) {
    if state.vault_dir().as_ref() == Some(vault) {
        state.emit(events::SYNC_CHANGED, sync);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GithubAuthState {
    pub logged_in: bool,
    pub login: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(
    tag = "status",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum GithubAuthStartOutcome {
    Started {
        user_code: String,
        verification_uri: String,
    },
    Failed {
        reason: AuthFailure,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum GithubAuthFinishOutcome {
    SignedIn { login: Option<String> },
    Failed { reason: AuthFailure },
}

/// 로그인 상태 — 토큰 자체는 화면에 오지 않는다
#[tauri::command(async)]
#[specta::specta]
pub fn github_auth_state(state: State<'_, AppState>) -> GithubAuthState {
    let team = state.team();
    if !team.signed_in() {
        return GithubAuthState {
            logged_in: false,
            login: None,
        };
    }
    GithubAuthState {
        logged_in: true,
        login: team.saved_user().map(|u| u.login),
    }
}

/// 로그인 시작 — 화면에 보여 줄 여덟 글자와 주소
#[tauri::command]
#[specta::specta]
pub async fn github_auth_start(
    state: State<'_, AppState>,
) -> Result<GithubAuthStartOutcome, CommandError> {
    let auth = Arc::clone(&state.team().auth);
    Ok(match blocking(move || auth.start()).await? {
        Ok(start) => GithubAuthStartOutcome::Started {
            user_code: start.user_code,
            verification_uri: start.verification_uri,
        },
        Err(reason) => GithubAuthStartOutcome::Failed { reason },
    })
}

/// 사람이 브라우저에서 승인할 때까지 기다린다 — 끝나면 GitHub 아이디를 물어 커밋 작성자로 적어 둔다
#[tauri::command]
#[specta::specta]
pub async fn github_auth_finish(
    state: State<'_, AppState>,
) -> Result<GithubAuthFinishOutcome, CommandError> {
    let team = Arc::clone(state.team());
    let auth = Arc::clone(&team.auth);
    if let Err(reason) = blocking(move || auth.finish()).await? {
        return Ok(GithubAuthFinishOutcome::Failed { reason });
    }
    let token = team.auth.token();
    let endpoints = team.auth.endpoints().clone();
    let asked = token.clone();
    let user = blocking(move || fetch_github_user(&endpoints, asked.as_deref())).await?;
    // 묻는 사이 로그아웃했거나 다른 계정으로 다시 로그인했으면 적지 않는다
    if let Some(user) = user.filter(|_| token.is_some() && team.auth.token() == token) {
        team.save_user(Some(&user));
        if let Some(git) = state.git() {
            git.set_user(Some(user));
        }
    }
    Ok(GithubAuthFinishOutcome::SignedIn {
        login: team.saved_user().map(|u| u.login),
    })
}

#[tauri::command(async)]
#[specta::specta]
pub fn github_sign_out(state: State<'_, AppState>) {
    let team = state.team();
    if let Err(err) = team.auth.sign_out() {
        crate::doki_warn!("could not remove the GitHub token: {err}");
    }
    team.save_user(None);
    if let Some(git) = state.git() {
        git.set_user(None);
    }
}

/// 팀 변경 받기 — 버튼이 부른다. 앱도 시작·보관함 전환·올리기 직전에 부른다
#[tauri::command]
#[specta::specta]
pub async fn sync_vault(state: State<'_, AppState>) -> Result<SyncState, CommandError> {
    let ctx = ctx_of(&state)?;
    let vault = ctx.vault.clone();
    let emit = state.emitter();
    let current = vault.clone();
    let sync = blocking(move || {
        ctx.sync(None, &|running| {
            if let Ok(value) = serde_json::to_value(running) {
                emit(events::SYNC_CHANGED, value);
            }
        })
    })
    .await?;
    publish(&state, &current, &sync);
    Ok(sync)
}

/// 지금 상태 — 수는 보관함에서 다시 센다. 보관함이 없으면 빈 상태
#[tauri::command]
#[specta::specta]
pub async fn get_sync_state(state: State<'_, AppState>) -> Result<SyncState, CommandError> {
    match ctx_of(&state) {
        Ok(ctx) => blocking(move || ctx.recount()).await,
        Err(_) => Ok(SyncState::default()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum ShareOutcome {
    Sent { url: String, added: bool },
    Failed { reason: ShareRefusal },
}

/// 안 올린 내 수정을 팀 확인 요청으로 — 열어 둔 요청이 있으면 거기에 더한다. include = 함께 보낼 새 문서
#[tauri::command]
#[specta::specta]
pub async fn share_edits(
    state: State<'_, AppState>,
    include: Vec<String>,
) -> Result<ShareOutcome, CommandError> {
    let Ok(ctx) = ctx_of(&state) else {
        return Ok(ShareOutcome::Failed {
            reason: ShareRefusal::NoVault,
        });
    };
    let vault = ctx.vault.clone();
    let emit = state.emitter();
    let (result, sync) = blocking(move || {
        let result = ctx.share(&include, &|running| {
            if let Ok(value) = serde_json::to_value(running) {
                emit(events::SYNC_CHANGED, value);
            }
        });
        (result, ctx.recount())
    })
    .await?;
    publish(&state, &vault, &sync);
    Ok(match result {
        Ok(shared) => ShareOutcome::Sent {
            url: shared.share.url,
            added: shared.added,
        },
        Err(reason) => ShareOutcome::Failed { reason },
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum ConflictRead {
    Sides { sides: ConflictSides },
    Failed { reason: ConflictFailure },
}

/// 고르기를 기다리는 문서의 두 내용 — 경로는 고르기를 기다리는 목록 안에 있어야 한다
#[tauri::command(async)]
#[specta::specta]
pub fn read_conflict(
    state: State<'_, AppState>,
    path: String,
) -> Result<ConflictRead, CommandError> {
    let ctx = ctx_of(&state)?;
    Ok(match conflict_sides(&ctx.git, &ctx.vault, &path) {
        Ok(sides) => ConflictRead::Sides { sides },
        Err(reason) => ConflictRead::Failed { reason },
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum ConflictResolve {
    Done { remaining: Vec<String> },
    Failed { reason: ConflictFailure },
}

/// 한 문서의 고르기를 끝낸다 — 고르지 않은 쪽은 옆에 남는다. 받기·저장과 같은 줄에 선다
#[tauri::command(async)]
#[specta::specta]
pub fn resolve_conflict(
    state: State<'_, AppState>,
    path: String,
    pick: ConflictPick,
) -> Result<ConflictResolve, CommandError> {
    let ctx = ctx_of(&state)?;
    let result = {
        let _git = state.vault_git_lock();
        finish_pick(&ctx.git, &ctx.vault, &path, pick)
    };
    Ok(match result {
        Ok(remaining) => {
            ctx.team.set_conflicts(&ctx.vault, remaining.clone());
            let sync = ctx.recount();
            publish(&state, &ctx.vault, &sync);
            // 고른 내용이 파일에 들어갔다 — 열린 문서·목록을 다시 읽게
            state.emit(events::WIKI_CHANGED, Vec::<String>::new());
            ConflictResolve::Done { remaining }
        }
        Err(reason) => ConflictResolve::Failed { reason },
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum PushOutcome {
    Pushed,
    Failed { reason: PushFailure },
}

fn push_failed(reason: PushFailure) -> Result<PushOutcome, CommandError> {
    Ok(PushOutcome::Failed { reason })
}

/// 연결한 팀 저장소 — 기억해 둔 공개 여부를 붙인다(여기서는 묻지 않는다)
#[tauri::command(async)]
#[specta::specta]
pub fn get_remote(state: State<'_, AppState>) -> Option<RemoteStatus> {
    let vault = state.vault_dir()?;
    let mut status = remote::read_remote(state.git()?, &vault)?;
    status.public = state
        .team()
        .visibility
        .remembered(&status.web_url)
        .flatten();
    Some(status)
}

/// GitHub 저장소 주소를 보관함에 연결하고 바로 올린다 — 공개 저장소·빈 저장소가 아닌 곳은 연결하지 않는다
#[tauri::command]
#[specta::specta]
pub async fn connect_remote(
    state: State<'_, AppState>,
    url: String,
) -> Result<PushOutcome, CommandError> {
    let ctx = ctx_of(&state)?;
    if vault_kind_of(&ctx.vault) != Some(VaultKind::Full) {
        return push_failed(PushFailure::ReadOnlyFolder);
    }
    let Some(url) = github_clone_url(&url) else {
        return push_failed(PushFailure::NotRepoUrl);
    };
    // 로그인 없이 나가면 GitHub 는 비공개 저장소를 "없다" 고 답한다
    if !ctx.team.signed_in() {
        return push_failed(PushFailure::Login);
    }
    let vault = ctx.vault.clone();
    let outcome = blocking(move || link_and_push(&ctx, &url)).await?;
    match outcome {
        Ok(sync) => {
            publish(&state, &vault, &sync);
            Ok(PushOutcome::Pushed)
        }
        Err(reason) => push_failed(reason),
    }
}

/// 연결하고 처음 올린다 — 공개 저장소·빈 저장소가 아닌 곳은 연결하지 않는다. 주소는 `github_clone_url` 을 거친 것.
/// 팀 저장소 만들기(`team_repo::create_team_repo`)도 같은 길이다 — 만든 저장소는 주소를 붙여 넣은 연결과 똑같이 이어진다
pub(crate) fn link_and_push(ctx: &SyncCtx, url: &str) -> Result<SyncState, PushFailure> {
    let web_url = url.strip_suffix(".git").unwrap_or(url).to_string();
    if ctx.team.visibility.check(&web_url) == Some(true) {
        return Err(PushFailure::PublicRepo);
    }
    let _git = ctx
        .git_lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // 빈 저장소가 아니면 올리기가 거절된다 — git 오류 대신 무엇을 해야 하는지로 먼저 말한다
    if remote::remote_has_commits(&ctx.git, &ctx.vault, url) == Some(true) {
        return Err(PushFailure::RepoNotEmpty);
    }
    remote::set_remote(&ctx.git, &ctx.vault, url).map_err(|e| PushFailure::Failed {
        detail: e.to_string(),
    })?;
    remote::push_vault(&ctx.git, &ctx.vault)?;
    drop(_git);
    Ok(ctx.recount())
}

/// 승인해 병합된 기본 브랜치를 GitHub 로 올린다 — 먼저 받고, 공개 저장소면 올리지 않는다
#[tauri::command]
#[specta::specta]
pub async fn push_remote(state: State<'_, AppState>) -> Result<PushOutcome, CommandError> {
    let ctx = ctx_of(&state)?;
    if vault_kind_of(&ctx.vault) != Some(VaultKind::Full) {
        return push_failed(PushFailure::ReadOnlyFolder);
    }
    let vault = ctx.vault.clone();
    let emit = state.emitter();
    let outcome = blocking(move || -> Result<SyncState, PushFailure> {
        // 올리기 직전 — 팀 것을 먼저 받아 두면 거절당하고 사유를 읽을 일이 없다
        let before = ctx.sync(None, &|running| {
            if let Ok(value) = serde_json::to_value(running) {
                emit(events::SYNC_CHANGED, value);
            }
        });
        if let Some(blocked) = before.push_blocked() {
            return Err(blocked);
        }
        if let Some(status) = remote::read_remote(&ctx.git, &ctx.vault)
            && ctx.team.visibility.check(&status.web_url) == Some(true)
        {
            return Err(PushFailure::PublicRepo);
        }
        remote::push_vault(&ctx.git, &ctx.vault)?;
        Ok(ctx.recount())
    })
    .await?;
    match outcome {
        Ok(sync) => {
            publish(&state, &vault, &sync);
            Ok(PushOutcome::Pushed)
        }
        Err(reason) => push_failed(reason),
    }
}

/// 이 컴퓨터의 연결만 지운다 — 이미 GitHub 에 올라간 것은 그대로 남는다
#[tauri::command(async)]
#[specta::specta]
pub fn disconnect_remote(state: State<'_, AppState>) -> Result<Option<RemoteStatus>, CommandError> {
    let ctx = ctx_of(&state)?;
    let before = remote::read_remote(&ctx.git, &ctx.vault);
    {
        let _git = state.vault_git_lock();
        remote::clear_remote(&ctx.git, &ctx.vault)
            .map_err(|e| CommandError::new(ErrorCode::SaveFailed, e.to_string()))?;
    }
    if let Some(before) = before {
        ctx.team.visibility.forget(&before.web_url);
    }
    Ok(remote::read_remote(&ctx.git, &ctx.vault))
}
