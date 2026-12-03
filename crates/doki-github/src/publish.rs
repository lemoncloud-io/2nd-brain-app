//! 승인한 것을 GitHub 에 보내기(Electron 판 `review/team-share.ts`) — 혼자 쓰는 내 저장소면 받기 → 공개 검사 → 기본 줄기 올리기,
//! 그 밖(구성원·조직·확인 못 함)이나 열린 확인 요청이 있으면 작업 브랜치를 올리고 확인 요청(PR)을 연다. 머지는 사람이 웹에서 한다.
//! 연 요청은 보관함 안(.git 아래, 커밋되지 않는 곳)에 기억해 둔다 — 앱을 다시 켜도 "팀 확인 중" 이 남고 되돌리기가 무엇을 닫을지 안다.
//! 파일 이름은 2nd-brain 때 것 그대로다(같은 보관함을 옛 판과 같이 읽는다).
//! ui-hangul-ignore: 개발자 주석

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use doki_git::{Git, SpawnOpts};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::api::{TIMEOUT, request};
use crate::pulls::{GithubFailure, NewPullRequest, PullRequest, repo_from_url};
use crate::remote::{PushFailure, REMOTE, push_failure, read_remote};
use crate::share::ShareFailure;
use crate::{Endpoints, SyncState, Visibility};

/// 팀이 확인 중인 것 하나 — 화면에는 "팀 확인 중 · 열어 보기" 로 보인다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TeamReview {
    /// PR 번호 — 화면으로 넘기려 u32(bigint 를 피한다)
    pub number: u32,
    pub url: String,
}

/// 승인 뒤 GitHub 쪽 결과 — 확인 요청을 열었거나(팀), 기본 줄기를 올렸거나(혼자), 둘 다 아니다(연결 없음).
/// 실패는 승인을 되돌리지 않고 사유만 얹는다
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ApprovedShare {
    pub team_review: Option<TeamReview>,
    pub share_error: Option<ShareFailure>,
    /// 기본 줄기를 올린 저장소 웹 주소 — 올리지 않았으면 None
    pub published: Option<String>,
    pub publish_error: Option<PushFailure>,
}

/// 바깥 일 — 공개 여부·올리기·PR·구성원 확인·받기. 시험이 갈아 끼운다
pub trait PublishDeps {
    /// 팀 저장소가 로그인 없이 보이는가 — 모르면 None(막지 않는다)
    fn is_public(&self, web_url: &str) -> Option<bool>;
    /// 작업 브랜치를 같은 이름으로 올린다
    fn push_branch(&self, branch: &str) -> Result<(), PushFailure>;
    fn open_pull_request(&self, input: &NewPullRequest<'_>) -> Result<PullRequest, GithubFailure>;
    /// 혼자 쓰는 내 저장소인가 — 확인하지 못하면 false
    fn is_personal(&self, url: &str) -> bool;
    /// 팀 변경 받기 — 올리기 직전에
    fn sync(&self) -> SyncState;
    /// 기본 줄기를 올린다
    fn push_default(&self) -> Result<(), PushFailure>;
}

/// 실제 바깥 일 — 공개 여부는 기억(`Visibility`)을 거쳐 묻고, 올리기는 보관함 git, REST 는 로그인 토큰으로
pub struct LivePublishDeps<'a> {
    pub git: &'a Git,
    pub vault: &'a Path,
    pub endpoints: &'a Endpoints,
    pub token: Option<String>,
    /// 로그인한 GitHub 아이디 — 모르면 혼자 저장소로 보지 않는다
    pub login: Option<String>,
    pub visibility: &'a Visibility,
    pub sync: &'a dyn Fn() -> SyncState,
}

impl PublishDeps for LivePublishDeps<'_> {
    fn is_public(&self, web_url: &str) -> Option<bool> {
        self.visibility.check(web_url)
    }

    fn push_branch(&self, branch: &str) -> Result<(), PushFailure> {
        crate::remote::push_branch_as(self.git, self.vault, branch, branch)
    }

    fn open_pull_request(&self, input: &NewPullRequest<'_>) -> Result<PullRequest, GithubFailure> {
        crate::pulls::create_pull_request(self.endpoints, self.token.as_deref(), input)
    }

    fn is_personal(&self, url: &str) -> bool {
        self.login.as_deref().is_some_and(|login| {
            is_personal_repo(self.endpoints, self.token.as_deref(), url, login)
        })
    }

    fn sync(&self) -> SyncState {
        (self.sync)()
    }

    fn push_default(&self) -> Result<(), PushFailure> {
        crate::remote::push_vault(self.git, self.vault)
    }
}

fn store(vault: &Path) -> PathBuf {
    vault.join(".git").join("2nd-brain-team-reviews.json")
}

/// 팀 확인 중인 것 전부 — 작업 브랜치 이름별
pub fn team_reviews(vault: &Path) -> BTreeMap<String, TeamReview> {
    fs::read(store(vault))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// 이 작업이 팀 확인 중인가
pub fn read_team_review(vault: &Path, branch: &str) -> Option<TeamReview> {
    team_reviews(vault).remove(branch)
}

fn write_team_reviews(vault: &Path, all: &BTreeMap<String, TeamReview>) -> std::io::Result<()> {
    let path = store(vault);
    let tmp = path.with_extension("json.tmp");
    fs::write(
        &tmp,
        serde_json::to_vec_pretty(all).map_err(std::io::Error::other)?,
    )?;
    fs::rename(&tmp, &path)
}

/// 혼자 쓰는 내 저장소인가 — github.com 주소이고, 주인이 나이고, 구성원이 나뿐이다.
/// 확인하지 못하면(권한·네트워크·모양) false — 남과 쓰는 저장소에 바로 올리지 않는 쪽이 안전하다
pub fn is_personal_repo(
    endpoints: &Endpoints,
    token: Option<&str>,
    url: &str,
    login: &str,
) -> bool {
    let trimmed = url.trim();
    let lower = trimmed.to_lowercase();
    // 주소 어딘가에 github.com 이 든 다른 서버를 GitHub 으로 보지 않는다
    if !(lower.starts_with("https://github.com/") || lower.starts_with("git@github.com:")) {
        return false;
    }
    let Some(repo) = repo_from_url(trimmed) else {
        return false;
    };
    let me = login.to_lowercase();
    if repo.owner.to_lowercase() != me {
        return false;
    }
    // 둘만 받아도 판정이 같다 — 나 말고 한 명이라도 있으면 거짓
    let path = format!(
        "/repos/{}/{}/collaborators?per_page=2",
        repo.owner, repo.repo
    );
    let Ok(reply) = request(endpoints, token, "GET", &path, None, TIMEOUT) else {
        return false;
    };
    if reply.status != 200 {
        return false;
    }
    let Value::Array(users) = reply.body else {
        return false;
    };
    users.iter().all(|user| {
        user.get("login")
            .and_then(Value::as_str)
            .is_some_and(|login| login.to_lowercase() == me)
    })
}

// ui-hangul-ignore: 팀에 여는 요청 제목 — 볼트 데이터처럼 화면 언어와 따로 간다
fn title_of(branch: &str) -> String {
    format!("wiki: {}", branch.strip_prefix("app/").unwrap_or(branch))
}

/// 작업 브랜치를 팀 저장소에 올리고 확인 요청을 연다 — 팀 저장소가 없으면 Ok(None)
pub fn share_approved(
    git: &Git,
    vault: &Path,
    branch: &str,
    deps: &dyn PublishDeps,
) -> Result<Option<TeamReview>, ShareFailure> {
    let Some(remote) = read_remote(git, vault) else {
        return Ok(None);
    };
    // 승인도 올리기다 — 올린 뒤에 뜨는 경고는 사후 통보다. 확인하지 못한 저장소는 막지 않는다
    if deps.is_public(&remote.web_url) == Some(true) {
        return Err(ShareFailure::PublicRepo);
    }
    let base = doki_vault::default_branch_of(git, vault)
        .ok()
        .flatten()
        .ok_or(ShareFailure::NoDefaultBranch)?;
    deps.push_branch(branch)
        .map_err(|reason| ShareFailure::Push { reason })?;
    let opened = deps
        .open_pull_request(&NewPullRequest {
            url: &remote.url,
            branch,
            base,
            title: &title_of(branch),
            body: "",
        })
        .map_err(|reason| ShareFailure::Github { reason })?;
    let number = u32::try_from(opened.number).map_err(|_| ShareFailure::Github {
        reason: GithubFailure::NoResult,
    })?;
    let review = TeamReview {
        number,
        url: opened.url,
    };
    let mut all = team_reviews(vault);
    all.insert(branch.to_string(), review.clone());
    if let Err(err) = write_team_reviews(vault, &all) {
        eprintln!("[doki] could not remember the team review: {err}");
    }
    Ok(Some(review))
}

/// 팀 확인 중이면 그 요청을 닫고 기억을 지운다. 닫지 못하면 기억을 남긴다 — 다시 시도할 수 있어야 한다
pub fn unshare(
    git: &Git,
    vault: &Path,
    branch: &str,
    close: &dyn Fn(&str, u64) -> Result<(), GithubFailure>,
) -> Result<(), GithubFailure> {
    let Some(review) = read_team_review(vault, branch) else {
        return Ok(());
    };
    // 팀 저장소 연결이 끊겼으면 닫을 곳이 없다 — 기억만 지운다(남기면 옛 요청을 계속 확인 중으로 본다)
    if let Some(remote) = read_remote(git, vault) {
        close(&remote.url, u64::from(review.number))?;
    }
    let mut all = team_reviews(vault);
    all.remove(branch);
    if let Err(err) = write_team_reviews(vault, &all) {
        eprintln!("[doki] could not forget the team review: {err}");
    }
    Ok(())
}

/// 승인한 것을 GitHub 에 보낸다 — 확정 잠금이 풀린 뒤에 부른다(잠금 안에서 받으면 바쁨으로 건너뛴다)
pub fn publish_approved(
    git: &Git,
    vault: &Path,
    branch: &str,
    deps: &dyn PublishDeps,
) -> ApprovedShare {
    let Some(remote) = read_remote(git, vault) else {
        return ApprovedShare::default();
    };
    let to_team = || match share_approved(git, vault, branch, deps) {
        Ok(review) => ApprovedShare {
            team_review: review,
            ..ApprovedShare::default()
        },
        Err(reason) => ApprovedShare {
            share_error: Some(reason),
            ..ApprovedShare::default()
        },
    };
    if !deps.is_personal(&remote.url) {
        return to_team();
    }
    let failed = |reason: PushFailure| ApprovedShare {
        publish_error: Some(reason),
        ..ApprovedShare::default()
    };
    // 순서는 "지금 올리기" 와 같다 — 받기 → 공개 검사 → 올리기
    let state = deps.sync();
    // 아직 열려 있는 확인 요청이 있으면 기본 줄기를 바로 올리지 않는다 — 요청과 기본 줄기가 어긋난다
    if state.shared.is_some() {
        return to_team();
    }
    if let Some(blocked) = state.push_blocked() {
        return failed(blocked);
    }
    if deps.is_public(&remote.web_url) == Some(true) {
        return failed(PushFailure::PublicRepo);
    }
    match deps.push_default() {
        Ok(()) => ApprovedShare {
            published: Some(remote.web_url),
            ..ApprovedShare::default()
        },
        Err(reason) => failed(reason),
    }
}

/// 팀 저장소의 작업 브랜치를 지운다 — 되돌리기가 끝난 뒤에
pub fn delete_remote_branch(git: &Git, vault: &Path, branch: &str) -> Result<(), PushFailure> {
    let refspec = format!(":refs/heads/{branch}");
    git.spawn(vault, &["push", REMOTE, &refspec], &SpawnOpts::default())
        .map(drop)
        .map_err(|run| push_failure(&run))
}
