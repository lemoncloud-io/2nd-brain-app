//! GitHub 로그인·팀 저장소 — device flow 로그인(토큰은 OS 키체인), REST(PR·공개 여부), 팀 변경 받기·충돌 고르기,
//! 팀 확인 요청(PR) 읽어 보기(review), 내 수정을 팀 확인 요청으로 보내기(Electron 판 `main/github/`·`vault/sync-service.ts`·`vault/remote-service.ts`·
//! `review/edit-share.ts`). 토큰은 github.com 으로 가는 git(`doki-git` 의 extraHeader)과 REST 에만 싣는다.
//! 실패는 종류(kind)로 돌려주고 문장은 렌더러 사전(`githubMain`·`syncMain`)이 만든다.
//! ui-hangul-ignore: 개발자 주석

pub mod api;
pub mod auth;
pub mod clone;
pub mod endpoints;
pub mod publish;
pub mod pulls;
pub mod remote;
pub mod repos;
pub mod review;
pub mod share;
pub mod sync;
pub mod user;

pub use api::{Reply, Unreached};
#[cfg(any(target_os = "macos", windows))]
pub use auth::KeychainStore;
pub use auth::{AuthFailure, AuthStart, DeviceAuth, MemoryStore, TokenStore};
pub use clone::{CloneFailure, clone_vault, clone_vault_into};
pub use endpoints::{Endpoints, VAULT_TEMPLATE};
pub use publish::{
    ApprovedShare, LivePublishDeps, PublishDeps, TeamReview, delete_remote_branch,
    publish_approved, read_team_review, unshare,
};
pub use pulls::{GithubFailure, PullRequest, Repo, close_pull_request, repo_from_url};
pub use remote::{PushFailure, RemoteStatus, Visibility, github_clone_url};
pub use repos::{
    Generated, InviteState, RepoFailure, RepoWhy, STARTER_NAME_TRIES, STARTER_REPO, TeamInvitation,
    TeamVault, TeamVaults, accept_invitation, create_team_repo, generate_from_template,
    invite_member, is_full_name, list_orgs, list_team_vaults, starter_repo_name,
};
pub use review::{
    DiffLine, FileStatus, Hunk, LineKind, PatchState, PullFile, PullFiles, PullSummary, list_pulls,
    pull_files,
};
pub use share::{EditShare, LiveShareDeps, ShareDeps, ShareFailure, Shared, SharedReview};
pub use sync::{
    ConflictPick, ConflictSides, Counts, ReceiveOpts, Received, SyncFailure, SyncSkip, SyncState,
    Via,
};
pub use user::parse_github_user;
