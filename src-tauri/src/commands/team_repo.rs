//! 팀 저장소 만들기·초대·참여·가져오기·조직/팀 보관함 목록 명령(Electron 판 `vault-handlers.ts` 의 createTeamRepo·inviteMember·
//! importVault·joinTeamVault 와 `github-handlers.ts` 의 githubOrgs·githubTeamVaults). 로직은 doki-github `repos`·`clone`,
//! 여기는 열린 보관함·로그인 토큰·폴더 고르기·알림만. 저장소는 늘 private 으로만 만든다.
//! 실패는 종류로 돌려주고 화면 문장은 어댑터가 사전으로 만든다. ui-hangul-ignore: 주석

use std::sync::Arc;

use doki_github::remote::read_remote;
use doki_github::{
    InviteState, PushFailure, RepoFailure, TeamInvitation, TeamVault, accept_invitation,
    clone_vault, github_clone_url,
};
use doki_vault::{VaultKind, vault_kind_of};
use serde::Serialize;
use tauri::State;

use super::team::{blocking, ctx_of, link_and_push, publish};
use super::vault::{VaultOpenError, VaultStatus, status, switch_to, with_error};
use crate::error::{CommandError, ErrorCode};
use crate::state::AppState;

/// 만든 저장소를 보관함에 잇지 못한 이유
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum LinkReason {
    /// 연결·첫 올리기가 거절됐다
    Push { reason: PushFailure },
    /// 연결 중 예기치 못한 오류 — 원문은 "자세히" 에
    Problem { detail: String },
}

/// 팀 저장소 만들기가 끝까지 가지 못한 이유
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum CreateFailure {
    /// 읽기 중심 폴더 — 저장소를 만들기 전에 막는다
    ReadOnlyFolder,
    /// GitHub 에 저장소가 생기지 않았다
    Github { failure: RepoFailure },
    /// 저장소는 GitHub 에 생겼다 — `connected` 면 이 보관함에 연결까지 됐고(지금 올리기로 다시 올린다), 아니면 `url` 로 직접 연결해야 한다.
    /// 같은 이름으로 다시 만들면 이미 있다고 거절되므로 "만들지 못했다" 와 다르게 말한다
    Link {
        reason: LinkReason,
        url: String,
        connected: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum CreateTeamRepoOutcome {
    Created { url: String },
    Failed { failure: CreateFailure },
}

/// 비공개 팀 저장소를 만들어 이 보관함에 잇고 처음 올린다 — `org` 가 없으면 내 계정 아래.
/// 만든 뒤의 연결·첫 올리기는 주소를 붙여 넣은 연결(`connect_remote`)과 같은 길이다
#[tauri::command]
#[specta::specta]
pub async fn create_team_repo(
    state: State<'_, AppState>,
    org: Option<String>,
    name: String,
) -> Result<CreateTeamRepoOutcome, CommandError> {
    let ctx = ctx_of(&state)?;
    if vault_kind_of(&ctx.vault) != Some(VaultKind::Full) {
        return Ok(CreateTeamRepoOutcome::Failed {
            failure: CreateFailure::ReadOnlyFolder,
        });
    }
    let auth = Arc::clone(&state.team().auth);
    let made = blocking(move || {
        doki_github::create_team_repo(
            auth.endpoints(),
            auth.token().as_deref(),
            org.as_deref(),
            &name,
        )
    })
    .await?;
    let url = match made {
        Ok(url) => url,
        Err(failure) => {
            return Ok(CreateTeamRepoOutcome::Failed {
                failure: CreateFailure::Github { failure },
            });
        }
    };
    // 저장소는 GitHub 에 생겼다 — 여기서부터의 실패는 "만들지 못했다" 가 아니다
    let vault = ctx.vault.clone();
    let linking = url.clone();
    let linked = tauri::async_runtime::spawn_blocking(move || link_and_push(&ctx, &linking)).await;
    let reason = match linked {
        Ok(Ok(sync)) => {
            publish(&state, &vault, &sync);
            return Ok(CreateTeamRepoOutcome::Created { url });
        }
        Ok(Err(reason)) => LinkReason::Push { reason },
        Err(err) => {
            crate::doki_warn!("team repo link failed: {err}");
            LinkReason::Problem {
                detail: err.to_string(),
            }
        }
    };
    // 만든 저장소에 연결됐는가 — 다른 저장소로 바꾸는 중이면 옛 연결이 남아 있을 수 있다
    let connected = state
        .git()
        .and_then(|git| read_remote(git, &vault))
        .is_some_and(|remote| remote.url == url);
    Ok(CreateTeamRepoOutcome::Failed {
        failure: CreateFailure::Link {
            reason,
            url,
            connected,
        },
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum InviteFailure {
    /// 팀 저장소에 먼저 연결해야 초대가 갈 곳이 있다
    LinkFirst,
    Github {
        failure: RepoFailure,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum InviteOutcome {
    Invited,
    /// 이미 들어와 있다
    Already,
    Failed {
        failure: InviteFailure,
    },
}

/// 연결해 둔 팀 저장소에 GitHub 아이디로 초대한다 — 주소는 화면이 보내지 않는다
#[tauri::command]
#[specta::specta]
pub async fn invite_member(
    state: State<'_, AppState>,
    username: String,
) -> Result<InviteOutcome, CommandError> {
    let remote = state
        .vault_dir()
        .and_then(|vault| read_remote(state.git()?, &vault));
    let Some(remote) = remote else {
        return Ok(InviteOutcome::Failed {
            failure: InviteFailure::LinkFirst,
        });
    };
    let auth = Arc::clone(&state.team().auth);
    let invited = blocking(move || {
        doki_github::invite_member(
            auth.endpoints(),
            auth.token().as_deref(),
            &remote.url,
            &username,
        )
    })
    .await?;
    Ok(match invited {
        Ok(InviteState::Invited) => InviteOutcome::Invited,
        Ok(InviteState::Already) => InviteOutcome::Already,
        Err(failure) => InviteOutcome::Failed {
            failure: InviteFailure::Github { failure },
        },
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum OrgsOutcome {
    Listed { orgs: Vec<String> },
    Failed { failure: RepoFailure },
}

/// 내가 속한 조직 — 팀 저장소를 어디에 만들지 고르는 목록
#[tauri::command]
#[specta::specta]
pub async fn github_orgs(state: State<'_, AppState>) -> Result<OrgsOutcome, CommandError> {
    let auth = Arc::clone(&state.team().auth);
    let listed =
        blocking(move || doki_github::list_orgs(auth.endpoints(), auth.token().as_deref())).await?;
    Ok(match listed {
        Ok(orgs) => OrgsOutcome::Listed { orgs },
        Err(failure) => OrgsOutcome::Failed { failure },
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum TeamVaultsOutcome {
    Listed {
        vaults: Vec<TeamVault>,
        invitations: Vec<TeamInvitation>,
    },
    Failed {
        failure: RepoFailure,
    },
}

/// 팀원이 들어갈 수 있는 보관함과 받은 초대
#[tauri::command]
#[specta::specta]
pub async fn github_team_vaults(
    state: State<'_, AppState>,
) -> Result<TeamVaultsOutcome, CommandError> {
    let auth = Arc::clone(&state.team().auth);
    let listed =
        blocking(move || doki_github::list_team_vaults(auth.endpoints(), auth.token().as_deref()))
            .await?;
    Ok(match listed {
        Ok(found) => TeamVaultsOutcome::Listed {
            vaults: found.vaults,
            invitations: found.invitations,
        },
        Err(failure) => TeamVaultsOutcome::Failed { failure },
    })
}

/// 팀 보관함을 받아 바로 연다 — GitHub 저장소 주소만 받는다. 받을 곳은 사람이 고르고, 받은 폴더를 그대로 연다.
/// 받은 초대(`invitation`)는 받을 곳을 고른 뒤에 수락한다 — 창을 닫고 그만두면 초대는 그대로 남는다.
/// 실패하면 설정을 바꾸지 않는다 — 열려 있던 보관함이 그대로 남는다
fn import_team_vault(
    state: &AppState,
    input: &str,
    invitation: Option<u64>,
) -> Result<VaultStatus, CommandError> {
    let Some(url) = github_clone_url(input) else {
        return Ok(with_error(state, VaultOpenError::NotRepoUrl));
    };
    if !state.team().signed_in() {
        return Ok(with_error(state, VaultOpenError::NeedLogin));
    }
    let Some(parent) = state.pick_folder() else {
        return Ok(status(state));
    };
    if let Some(id) = invitation {
        let auth = state.team().auth.as_ref();
        if let Err(failure) = accept_invitation(auth.endpoints(), auth.token().as_deref(), id) {
            return Ok(with_error(state, VaultOpenError::Invite { failure }));
        }
    }
    let git = state
        .git()
        .ok_or_else(|| CommandError::bare(ErrorCode::GitMissing))?;
    match clone_vault(git, &url, &parent) {
        Ok(dir) => switch_to(state, &dir),
        Err(reason) => Ok(with_error(state, VaultOpenError::Clone { reason })),
    }
}

/// 주소를 붙여 넣어 팀 보관함을 받아 연다
#[tauri::command(async)]
#[specta::specta]
pub fn vault_import(state: State<'_, AppState>, url: String) -> Result<VaultStatus, CommandError> {
    import_team_vault(&state, &url, None)
}

/// 목록에서 고른 팀 보관함에 들어간다 — 받은 초대면 번호를 같이 보내 수락하고 받는다. 주소는 붙여 넣기와 같은 판정을 다시 탄다.
/// 번호와 주소를 서로 맞춰 보지는 않는다 — 수락은 이 계정 앞으로 온 초대에만 되고, 받는 것은 그 주소가 볼 수 있을 때뿐이다
#[tauri::command(async)]
#[specta::specta]
pub fn vault_join_team(
    state: State<'_, AppState>,
    url: String,
    invitation_id: Option<f64>,
) -> Result<VaultStatus, CommandError> {
    // 번호가 안전한 정수가 아니면 받을 곳을 고른 뒤 수락 단계에서 "초대를 알 수 없다" 로 거절된다(0 으로 넘긴다)
    let invitation = invitation_id.map(|id| {
        if id.fract() == 0.0 && (1.0..=9_007_199_254_740_991.0).contains(&id) {
            id as u64
        } else {
            0
        }
    });
    import_team_vault(&state, &url, invitation)
}
