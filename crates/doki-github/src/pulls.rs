//! 팀 저장소에 PR 열기 — 앱은 여는 것까지만 한다. 머지는 사람이 GitHub 웹에서 한다(Electron 판 `github/pull-request.ts`).
//! `gh` CLI 는 쓰지 않는다(현장에서 `gh auth login` 이 막혔다).
//! ui-hangul-ignore: 개발자 주석

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::Endpoints;
use crate::api::{TIMEOUT, Unreached, request};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    pub owner: String,
    pub repo: String,
}

static GITHUB_REPO: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"github\.com[/:]([A-Za-z0-9-]+)/([A-Za-z0-9._-]+?)(?:\.git)?/?$")
        .expect("repo pattern")
});

/// 저장소 주소 → owner·repo. GitHub 주소가 아니면 None
pub fn repo_from_url(url: &str) -> Option<Repo> {
    let caps = GITHUB_REPO.captures(url.trim())?;
    Some(Repo {
        owner: caps[1].into(),
        repo: caps[2].into(),
    })
}

/// REST 실패 — 문장은 렌더러 사전 `githubMain.*`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum GithubFailure {
    NeedLogin,
    Offline,
    AlreadySent,
    OrgBlocked,
    NoPushRight {
        status: u16,
    },
    /// 읽기(확인 요청 보기)에서 403 — 저장소를 볼 권한이 없다(보내기와 다른 문장)
    NoReadRight {
        status: u16,
    },
    RepoNotFound,
    SendFailed {
        status: u16,
        message: Option<String>,
    },
    NotGithubRepo,
    NoResult,
}

impl From<Unreached> for GithubFailure {
    fn from(value: Unreached) -> Self {
        match value {
            Unreached::Login => Self::NeedLogin,
            Unreached::Offline => Self::Offline,
        }
    }
}

/// GitHub API 응답 → 종류
pub(crate) fn api_failure(status: u16, body: &Map<String, Value>) -> GithubFailure {
    let message = body
        .get("message")
        .and_then(Value::as_str)
        .map(str::to_string);
    let mut detail = message.clone().unwrap_or_default();
    if let Some(errors) = body.get("errors").and_then(Value::as_array) {
        for e in errors {
            if let Some(m) = e.get("message").and_then(Value::as_str) {
                detail.push(' ');
                detail.push_str(m);
            }
        }
    }
    let lower = detail.to_lowercase();
    if lower.contains("already exists") {
        return GithubFailure::AlreadySent;
    }
    if status == 403
        && ["saml", "sso", "organization"]
            .iter()
            .any(|w| lower.contains(w))
    {
        return GithubFailure::OrgBlocked;
    }
    match status {
        401 | 403 => GithubFailure::NoPushRight { status },
        404 => GithubFailure::RepoNotFound,
        _ => GithubFailure::SendFailed { status, message },
    }
}

fn call(
    endpoints: &Endpoints,
    token: Option<&str>,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<Map<String, Value>, GithubFailure> {
    let reply = request(endpoints, token, method, path, body, TIMEOUT)?;
    // 객체가 아닌 본문(빈 본문 포함)은 빈 객체로 읽는다 — 필드는 부르는 쪽이 하나씩 본다
    let body = match reply.body {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    if !(200..300).contains(&reply.status) {
        return Err(api_failure(reply.status, &body));
    }
    Ok(body)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
pub struct PullRequest {
    pub number: u64,
    pub url: String,
}

pub struct NewPullRequest<'a> {
    pub url: &'a str,
    pub branch: &'a str,
    pub base: &'a str,
    pub title: &'a str,
    pub body: &'a str,
}

pub fn create_pull_request(
    endpoints: &Endpoints,
    token: Option<&str>,
    input: &NewPullRequest<'_>,
) -> Result<PullRequest, GithubFailure> {
    let repo = repo_from_url(input.url).ok_or(GithubFailure::NotGithubRepo)?;
    let body = call(
        endpoints,
        token,
        "POST",
        &format!("/repos/{}/{}/pulls", repo.owner, repo.repo),
        Some(&json!({
            "title": input.title,
            "head": input.branch,
            "base": input.base,
            "body": input.body,
        })),
    )?;
    match (
        body.get("number").and_then(Value::as_u64),
        body.get("html_url").and_then(Value::as_str),
    ) {
        (Some(number), Some(url)) => Ok(PullRequest {
            number,
            url: url.into(),
        }),
        _ => Err(GithubFailure::NoResult),
    }
}

/// 연 PR 을 닫는다 — 되돌린 승인을 팀 확인에서 거둘 때
pub fn close_pull_request(
    endpoints: &Endpoints,
    token: Option<&str>,
    url: &str,
    number: u64,
) -> Result<(), GithubFailure> {
    let repo = repo_from_url(url).ok_or(GithubFailure::NotGithubRepo)?;
    call(
        endpoints,
        token,
        "PATCH",
        &format!("/repos/{}/{}/pulls/{number}", repo.owner, repo.repo),
        Some(&json!({ "state": "closed" })),
    )
    .map(drop)
}

/// 열어 둔 PR 이 아직 열려 있나 — 머지·닫힘이면 false, 물어보지 못했으면 None
pub fn pull_request_open(
    endpoints: &Endpoints,
    token: Option<&str>,
    url: &str,
    number: u64,
) -> Option<bool> {
    let repo = repo_from_url(url)?;
    let body = call(
        endpoints,
        token,
        "GET",
        &format!("/repos/{}/{}/pulls/{number}", repo.owner, repo.repo),
        None,
    )
    .ok()?;
    Some(body.get("state").and_then(Value::as_str) == Some("open"))
}
