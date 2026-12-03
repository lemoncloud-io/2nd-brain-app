//! 팀 저장소 — 대표가 앱에서 비공개 저장소를 만들고 팀원을 GitHub 아이디로 초대하고, 팀원이 들어갈 수 있는 보관함을
//! 골라 받는다(Electron 판 `github/repos.ts`). 사람은 GitHub 화면을 오가지 않는다.
//! 저장소는 **언제나 private** 으로만 만든다. 실패는 종류(`RepoWhy`)로 돌려주고 문장은 렌더러 사전 `githubMain.*` 이 만든다 —
//! GitHub 가 한 말은 `detail`("자세히")에만 남는다.
//! ui-hangul-ignore: 개발자 주석

use std::sync::LazyLock;
use std::thread;

use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};

use crate::Endpoints;
use crate::api::{Reply, TIMEOUT, Unreached, request};
use crate::pulls::repo_from_url;
use crate::user::is_login;

/// GitHub 저장소 이름 규칙 — 영문·숫자·`.`·`_`·`-`, 100자 이하. `.`·`..` 는 경로라 받지 않는다
static REPO_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9._-]{1,100}$").expect("repo name pattern"));

/// 조직이 OAuth 앱 접근을 막아 두었다는 GitHub 의 말
static OAUTH_RESTRICTED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)oauth app access restrictions").expect("oauth pattern"));

static ALREADY_EXISTS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)already exists").expect("exists pattern"));

/// 조직을 읽을 수 있는 권한(read:org 이상)이 권한 목록에 있는가
static ORG_SCOPE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(^|[\s,])(read|write|admin):org([\s,]|$)").expect("scope"));

/// 저장소마다 보관함인지 한 번씩 묻는다 — 최근에 올린 순으로 이만큼만(사람이 고르기에도 충분하다)
const LOOK_AT_MOST: usize = 30;
const VAULT_MARK: &str = "VAULT_RULES.md";
const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

/// 실패의 종류 — 문장은 렌더러 사전(`githubMain.*`)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum RepoWhy {
    /// 로그인하지 않아 보내지 않았다
    Login,
    /// 보냈는데 닿지 못했다
    Offline,
    /// 401 — 로그인이 풀렸다
    SignedOut,
    BadRepoName,
    NoOrg,
    NoRepoUrl,
    RepoExists,
    OrgBlocksApp {
        org: String,
    },
    OrgNoRight {
        org: String,
    },
    CreateFailed {
        status: u16,
    },
    BadUsername,
    NotGithubRepo,
    NoSuchUser {
        name: String,
    },
    UserCheckFailed {
        status: u16,
    },
    NoInviteRight,
    InviteFailed {
        status: u16,
    },
    OrgsFailed,
    /// 조직을 읽을 권한이 없는 예전 로그인 — 다시 로그인하면 보인다
    ReloginOrgs,
    JoinableFailed,
    VaultCheckFailed,
    UnknownInvite,
    AcceptFailed {
        status: u16,
    },
    /// 첫 실행 — 저장소를 만들 계정을 알 수 없다
    NoOwner,
    /// 첫 실행 — 템플릿으로 저장소를 만들지 못했다
    StarterFailed {
        status: u16,
    },
    /// 첫 실행 — 그 이름(`doki`, `doki-2`…)이 다 차 있다
    StarterTaken {
        name: String,
        tries: u32,
    },
}

/// 실패 하나 — `detail` = GitHub 가 한 말, `link` = 사람이 가서 풀 수 있는 설정 주소
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
pub struct RepoFailure {
    pub why: RepoWhy,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

impl RepoFailure {
    fn plain(why: RepoWhy) -> Self {
        Self {
            why,
            detail: None,
            link: None,
        }
    }

    /// `doki`·`doki-2`… 이름이 다 차 있다 — 템플릿 길과 뼈대 길이 같은 실패를 낸다
    pub fn starter_taken() -> Self {
        Self::plain(RepoWhy::StarterTaken {
            name: STARTER_REPO.into(),
            tries: STARTER_NAME_TRIES,
        })
    }

    fn said(why: RepoWhy, body: &Value) -> Self {
        Self {
            why,
            detail: github_said(body),
            link: None,
        }
    }
}

impl From<Unreached> for RepoFailure {
    fn from(value: Unreached) -> Self {
        Self::plain(match value {
            Unreached::Login => RepoWhy::Login,
            Unreached::Offline => RepoWhy::Offline,
        })
    }
}

/// GitHub 가 한 말 — message 와 errors[].message 를 한 줄로. 사람에게는 "자세히" 로만 보인다
fn github_said(body: &Value) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    if let Some(message) = body.get("message").and_then(Value::as_str) {
        parts.push(message);
    }
    if let Some(errors) = body.get("errors").and_then(Value::as_array) {
        parts.extend(errors.iter().filter_map(|e| e.get("message")?.as_str()));
    }
    parts.retain(|p| !p.is_empty());
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn call(
    endpoints: &Endpoints,
    token: Option<&str>,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<Reply, RepoFailure> {
    Ok(request(endpoints, token, method, path, body, TIMEOUT)?)
}

fn field<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key)
}

/// 첫 실행 저장소 이름 — 겹치면 `doki-2`… 이만큼까지
pub const STARTER_REPO: &str = "doki";
pub const STARTER_NAME_TRIES: u32 = 10;

pub fn starter_repo_name(n: u32) -> String {
    if n == 1 {
        STARTER_REPO.to_string()
    } else {
        format!("{STARTER_REPO}-{n}")
    }
}

/// `owner/name` — 앱이 저장소 주소를 만들기 전에 거른다
static FULL_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9-]+/[A-Za-z0-9._-]+$").expect("full name pattern"));

pub fn is_full_name(value: &str) -> bool {
    FULL_NAME.is_match(value)
}

/// 템플릿으로 만들기 결과 — 만든 저장소(`owner/name`), 또는 템플릿을 볼 수 없다(404, GitHub 가 한 말)
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Generated {
    Repo(String),
    TemplateHidden(Option<String>),
}

/// 템플릿 저장소로 내 계정에 비공개 저장소를 만든다 — 이름이 겹치면 `doki-2`… 로 다시.
/// 템플릿을 볼 수 없으면(404) `TemplateHidden` — 부르는 쪽이 앱 뼈대로 대신 만든다
pub fn generate_from_template(
    endpoints: &Endpoints,
    token: Option<&str>,
    template: &str,
    owner: &str,
) -> Result<Generated, RepoFailure> {
    if !is_full_name(template) || !is_login(owner) {
        return Err(RepoFailure::plain(RepoWhy::NoOwner));
    }
    let path = format!("/repos/{template}/generate");
    for n in 1..=STARTER_NAME_TRIES {
        let name = starter_repo_name(n);
        let body = json!({
            "owner": owner,
            "name": name,
            "private": true,
            "include_all_branches": false,
            // ui-hangul-ignore: GitHub 저장소 설명 — 저장소 데이터(D8)
            "description": "Doki 자료 보관함",
        });
        let reply = call(endpoints, token, "POST", &path, Some(&body))?;
        match reply.status {
            201 => {
                let made = field(&reply.body, "full_name")
                    .and_then(Value::as_str)
                    .filter(|full| is_full_name(full));
                // 저장소는 생겼다 — 이름을 못 읽어도 보낸 이름으로 이어 간다(실패로 돌리면 다시 누를 때 하나 더 만든다)
                return Ok(Generated::Repo(
                    made.map_or_else(|| format!("{owner}/{name}"), str::to_string),
                ));
            }
            422 if ALREADY_EXISTS.is_match(&github_said(&reply.body).unwrap_or_default()) => {}
            404 => return Ok(Generated::TemplateHidden(github_said(&reply.body))),
            401 => return Err(RepoFailure::said(RepoWhy::SignedOut, &reply.body)),
            status => {
                return Err(RepoFailure::said(
                    RepoWhy::StarterFailed { status },
                    &reply.body,
                ));
            }
        }
    }
    Err(RepoFailure::starter_taken())
}

/// 내가 속한 조직 — 팀 저장소를 어디에 만들지 고르는 목록. 조직을 읽을 권한(read:org)이 없는 예전 로그인이면
/// 다시 로그인하라고 돌려준다 — 권한 목록 헤더로도 본다(조직이 빈 목록으로 오면 "조직이 없다" 와 가려지지 않는다)
pub fn list_orgs(endpoints: &Endpoints, token: Option<&str>) -> Result<Vec<String>, RepoFailure> {
    let reply = call(endpoints, token, "GET", "/user/orgs?per_page=100", None)?;
    let can_read_orgs = reply
        .scopes
        .as_deref()
        .is_none_or(|scopes| ORG_SCOPE.is_match(scopes));
    // 401 = 로그인이 풀렸다(만들기도 안 된다) · 403·권한 목록에 read:org 없음 = 예전 로그인(내 계정은 된다)
    if reply.status == 401 {
        return Err(RepoFailure::plain(RepoWhy::SignedOut));
    }
    if reply.status == 403 || !can_read_orgs {
        return Err(RepoFailure::plain(RepoWhy::ReloginOrgs));
    }
    let Some(list) = reply.body.as_array().filter(|_| reply.status == 200) else {
        return Err(RepoFailure::said(RepoWhy::OrgsFailed, &reply.body));
    };
    Ok(list
        .iter()
        .filter_map(|org| field(org, "login")?.as_str())
        .filter(|login| is_login(login))
        .map(str::to_string)
        .collect())
}

/// 비공개 팀 저장소를 만든다 — `org` 가 None 이면 내 계정 아래. 만든 저장소의 받을 주소(https)를 돌려준다.
/// 공개 저장소는 만들지 않는다: 요청 본문의 `private` 은 true 로 고정이다
pub fn create_team_repo(
    endpoints: &Endpoints,
    token: Option<&str>,
    org: Option<&str>,
    name: &str,
) -> Result<String, RepoFailure> {
    let name = name.trim();
    if !REPO_NAME.is_match(name) || name == "." || name == ".." {
        return Err(RepoFailure::plain(RepoWhy::BadRepoName));
    }
    if org.is_some_and(|org| !is_login(org)) {
        return Err(RepoFailure::plain(RepoWhy::NoOrg));
    }
    let path = org.map_or_else(|| "/user/repos".to_string(), |o| format!("/orgs/{o}/repos"));
    let body = json!({
        "name": name,
        "private": true,
        // ui-hangul-ignore: GitHub 저장소 설명 — 팀이 보는 저장소 데이터(D8)
        "description": "Doki 팀 보관함",
    });
    let reply = call(endpoints, token, "POST", &path, Some(&body))?;
    if reply.status == 201 {
        let url = field(&reply.body, "clone_url").and_then(Value::as_str);
        return match url {
            Some(url) if repo_from_url(url).is_some() => Ok(url.to_string()),
            _ => Err(RepoFailure::said(RepoWhy::NoRepoUrl, &reply.body)),
        };
    }
    let said = github_said(&reply.body).unwrap_or_default();
    if reply.status == 422 && ALREADY_EXISTS.is_match(&said) {
        return Err(RepoFailure::said(RepoWhy::RepoExists, &reply.body));
    }
    if let Some(org) = org
        && reply.status == 403
        && OAUTH_RESTRICTED.is_match(&said)
    {
        return Err(RepoFailure {
            link: Some(format!(
                "https://github.com/organizations/{org}/settings/oauth_application_policy"
            )),
            ..RepoFailure::said(RepoWhy::OrgBlocksApp { org: org.into() }, &reply.body)
        });
    }
    if reply.status == 401 {
        return Err(RepoFailure::said(RepoWhy::SignedOut, &reply.body));
    }
    if let Some(org) = org
        && (reply.status == 403 || reply.status == 404)
    {
        return Err(RepoFailure::said(
            RepoWhy::OrgNoRight { org: org.into() },
            &reply.body,
        ));
    }
    Err(RepoFailure::said(
        RepoWhy::CreateFailed {
            status: reply.status,
        },
        &reply.body,
    ))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum InviteState {
    Invited,
    /// 이미 들어와 있다
    Already,
}

/// 팀 저장소에 팀원을 GitHub 아이디로 초대한다(쓰기 권한). 오타가 남에게 가지 않게 있는 아이디인지 먼저 본다.
/// 초대받은 사람은 GitHub 알림·이메일에서 수락한다 — 수락하기 전에는 저장소가 보이지 않는다
pub fn invite_member(
    endpoints: &Endpoints,
    token: Option<&str>,
    url: &str,
    username: &str,
) -> Result<InviteState, RepoFailure> {
    let username = username.trim();
    if !is_login(username) {
        return Err(RepoFailure::plain(RepoWhy::BadUsername));
    }
    let repo = repo_from_url(url).ok_or_else(|| RepoFailure::plain(RepoWhy::NotGithubRepo))?;
    let user = call(endpoints, token, "GET", &format!("/users/{username}"), None)?;
    match user.status {
        200 => {}
        404 => {
            return Err(RepoFailure::plain(RepoWhy::NoSuchUser {
                name: username.into(),
            }));
        }
        401 => return Err(RepoFailure::said(RepoWhy::SignedOut, &user.body)),
        status => {
            return Err(RepoFailure::said(
                RepoWhy::UserCheckFailed { status },
                &user.body,
            ));
        }
    }
    let reply = call(
        endpoints,
        token,
        "PUT",
        &format!(
            "/repos/{}/{}/collaborators/{username}",
            repo.owner, repo.repo
        ),
        Some(&json!({ "permission": "push" })),
    )?;
    match reply.status {
        201 => Ok(InviteState::Invited),
        204 => Ok(InviteState::Already),
        403 | 404 => Err(RepoFailure::said(RepoWhy::NoInviteRight, &reply.body)),
        401 => Err(RepoFailure::said(RepoWhy::SignedOut, &reply.body)),
        status => Err(RepoFailure::said(
            RepoWhy::InviteFailed { status },
            &reply.body,
        )),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TeamVault {
    pub full_name: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TeamInvitation {
    /// 초대 번호 — 화면으로 가는 숫자는 u32 범위다(GitHub 초대 번호는 그보다 훨씬 작다)
    pub id: u32,
    pub full_name: String,
    pub url: String,
    pub inviter: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
pub struct TeamVaults {
    pub vaults: Vec<TeamVault>,
    pub invitations: Vec<TeamInvitation>,
}

/// 받을 주소가 GitHub https 주소일 때만 — 다른 모양은 받기가 로그인 토큰을 싣지 못한다
fn clone_url_of(repo: &Value) -> Option<&str> {
    let url = field(repo, "clone_url")?.as_str()?;
    (url.starts_with("https://github.com/") && repo_from_url(url).is_some()).then_some(url)
}

/// 팀원이 들어갈 수 있는 보관함 — 내 저장소·초대받아 들어간 저장소·조직 저장소 중 보관함(`VAULT_RULES.md` 가 있는 것)과,
/// 아직 수락하지 않은 초대. 팀원은 주소를 몰라도 여기서 골라 받는다
pub fn list_team_vaults(
    endpoints: &Endpoints,
    token: Option<&str>,
) -> Result<TeamVaults, RepoFailure> {
    let (repos, invites) = thread::scope(|scope| {
        let invites = scope.spawn(|| {
            call(
                endpoints,
                token,
                "GET",
                "/user/repository_invitations",
                None,
            )
        });
        let repos = call(
            endpoints,
            token,
            "GET",
            "/user/repos?affiliation=owner,collaborator,organization_member&sort=pushed&per_page=100",
            None,
        );
        (repos, invites.join().expect("invitations thread"))
    });
    let repos = repos?;
    if repos.status == 401 {
        return Err(RepoFailure::plain(RepoWhy::SignedOut));
    }
    let Some(list) = repos.body.as_array().filter(|_| repos.status == 200) else {
        return Err(RepoFailure::said(RepoWhy::JoinableFailed, &repos.body));
    };
    // 이름은 받을 주소에서 읽는다 — 주소와 이름이 어긋나지 않고, 경로에 들어갈 조각도 검사된 것이다
    let candidates: Vec<TeamVault> = list
        .iter()
        .filter_map(|repo| {
            let url = clone_url_of(repo)?;
            let parts = repo_from_url(url)?;
            Some(TeamVault {
                full_name: format!("{}/{}", parts.owner, parts.repo),
                url: url.to_string(),
            })
        })
        .take(LOOK_AT_MOST)
        .collect();
    // 200 = 보관함 · 404 = 보관함 아님 · 그 밖(한도·네트워크) = 모른다
    let marks: Vec<Option<bool>> = thread::scope(|scope| {
        let asks: Vec<_> = candidates
            .iter()
            .map(|repo| {
                scope.spawn(move || {
                    let path = format!("/repos/{}/contents/{VAULT_MARK}", repo.full_name);
                    match call(endpoints, token, "GET", &path, None) {
                        Ok(reply) if reply.status == 200 => Some(true),
                        Ok(reply) if reply.status == 404 => Some(false),
                        _ => None,
                    }
                })
            })
            .collect();
        asks.into_iter()
            .map(|ask| ask.join().expect("vault mark thread"))
            .collect()
    });
    // 하나도 확인하지 못했다 — "들어갈 수 있는 보관함이 없어요" 로 읽히면 엉뚱한 사람을 찾게 된다
    if !candidates.is_empty() && marks.iter().all(Option::is_none) {
        return Err(RepoFailure::plain(RepoWhy::VaultCheckFailed));
    }
    let vaults = candidates
        .into_iter()
        .zip(&marks)
        .filter(|(_, mark)| **mark == Some(true))
        .map(|(vault, _)| vault)
        .collect();
    // 초대를 읽지 못해도 보관함 목록은 보여 준다 — 초대는 GitHub 알림에서도 수락할 수 있다
    let invitations = match invites {
        Ok(reply) if reply.status == 200 => reply
            .body
            .as_array()
            .map(|list| list.iter().filter_map(invitation).collect())
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    Ok(TeamVaults {
        vaults,
        invitations,
    })
}

fn invitation(invite: &Value) -> Option<TeamInvitation> {
    let id = u32::try_from(field(invite, "id")?.as_u64()?).ok()?;
    let repo = field(invite, "repository")?;
    let full_name = field(repo, "full_name")?.as_str()?;
    let url = clone_url_of(repo)?;
    let inviter = field(invite, "inviter")
        .and_then(|i| field(i, "login"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    Some(TeamInvitation {
        id,
        full_name: full_name.into(),
        url: url.into(),
        inviter: inviter.into(),
    })
}

/// 받은 초대를 수락한다 — 그 뒤로 저장소가 보이고 받을 수 있다
pub fn accept_invitation(
    endpoints: &Endpoints,
    token: Option<&str>,
    id: u64,
) -> Result<(), RepoFailure> {
    if id == 0 || id > MAX_SAFE_INTEGER {
        return Err(RepoFailure::plain(RepoWhy::UnknownInvite));
    }
    let reply = call(
        endpoints,
        token,
        "PATCH",
        &format!("/user/repository_invitations/{id}"),
        None,
    )?;
    match reply.status {
        200 | 204 => Ok(()),
        401 => Err(RepoFailure::said(RepoWhy::SignedOut, &reply.body)),
        // 이미 수락했다(수락 뒤 받기가 실패해 다시 누름) — 받기로 넘어간다. 취소된 초대면 받기가 찾지 못했다고 말한다
        404 => Ok(()),
        status => Err(RepoFailure::said(
            RepoWhy::AcceptFailed { status },
            &reply.body,
        )),
    }
}
