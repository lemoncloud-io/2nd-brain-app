//! 팀 저장소 연결·올리기·공개 여부(Electron 판 `vault/remote-service.ts`). 기본 브랜치에는 승인해 병합된 것만 든다.
//! 로그인은 앱의 GitHub 토큰 하나다 — `doki-git` 이 github.com 으로 가는 요청에만 싣는다.
//! ui-hangul-ignore: 개발자 주석

use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use doki_git::{FailureCause, Git, GitFailure, GitFailureKind, SpawnOpts, failure_kind};
use regex::Regex;
use serde::Serialize;

use crate::Endpoints;
use crate::api::anonymous;
use crate::pulls::repo_from_url;

pub const REMOTE: &str = "origin";

/// 연결한 팀 저장소 — `public` 은 로그인 없이 보이는지 확인한 결과(확인하지 못했으면 없다)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RemoteStatus {
    pub url: String,
    pub web_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public: Option<bool>,
}

/// 연결한 주소 그대로 — `remote get-url` 은 git 의 주소 바꿔 쓰기(`insteadOf`)를 거친 뒤라 사람이 넣은 주소가 아닐 수 있다
pub fn read_remote(git: &Git, vault: &Path) -> Option<RemoteStatus> {
    let key = format!("remote.{REMOTE}.url");
    let url = git
        .run(vault, &["config", "--get", &key])
        .ok()?
        .trim()
        .to_string();
    if url.is_empty() {
        return None;
    }
    let web_url = url.strip_suffix(".git").unwrap_or(&url).to_string();
    Some(RemoteStatus {
        url,
        web_url,
        public: None,
    })
}

pub fn set_remote(git: &Git, vault: &Path, url: &str) -> Result<(), doki_git::GitError> {
    if read_remote(git, vault).is_some() {
        git.run(vault, &["remote", "set-url", REMOTE, url])?;
    } else {
        git.run(vault, &["remote", "add", REMOTE, url])?;
    }
    Ok(())
}

/// 이 컴퓨터의 연결만 지운다 — GitHub 에 올라간 내용은 그대로 남는다
pub fn clear_remote(git: &Git, vault: &Path) -> Result<(), doki_git::GitError> {
    if read_remote(git, vault).is_some() {
        git.run(vault, &["remote", "remove", REMOTE])?;
    }
    Ok(())
}

static GITHUB_INPUT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:https?://)?(?:www\.)?github\.com/([A-Za-z0-9-]+)/([A-Za-z0-9._-]+?)(?:\.git)?/?$",
    )
    .expect("github url pattern")
});

/// 사람이 붙여 넣은 GitHub 저장소 주소 → clone 주소(`src/shared/github-url.ts` 와 같은 판정). 아니면 None
pub fn github_clone_url(input: &str) -> Option<String> {
    let caps = GITHUB_INPUT.captures(input.trim())?;
    Some(format!("https://github.com/{}/{}.git", &caps[1], &caps[2]))
}

/// 로그인하지 않은 채로 그 저장소가 보이는가. 200 = 누구나 본다(공개). 404 = 로그인 없이는 안 보인다.
/// 그 밖(403 한도·네트워크 실패·GitHub 주소가 아님)은 판정하지 않는다 — 확인하지 못한 것을 비공개라고 단정하지 않는다
pub fn is_public_repo(endpoints: &Endpoints, web_url: &str) -> Option<bool> {
    let repo = repo_from_url(web_url)?;
    let reply = anonymous(
        endpoints,
        &format!("/repos/{}/{}", repo.owner, repo.repo),
        Duration::from_secs(5),
    )
    .ok()?;
    match reply.status {
        200 => Some(true),
        404 => Some(false),
        _ => None,
    }
}

/// 공개 여부 기억 — 저장소 주소마다 10분에 한 번만 묻는다. 비인증 GitHub API 는 IP 당 시간 60회라
/// 화면 갱신마다 물으면 사내 NAT 뒤 한 팀이 한도를 함께 태우고, 그 뒤엔 경고가 조용히 사라진다
pub struct Visibility {
    endpoints: Endpoints,
    seen: Mutex<HashMap<String, (Option<bool>, Instant)>>,
}

const VISIBILITY_TTL: Duration = Duration::from_secs(10 * 60);

impl Visibility {
    pub fn new(endpoints: Endpoints) -> Self {
        Self {
            endpoints,
            seen: Mutex::new(HashMap::new()),
        }
    }

    /// 기억해 둔 답 — 물어본 적 없거나 낡았으면 바깥 None
    pub fn remembered(&self, web_url: &str) -> Option<Option<bool>> {
        let seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let (answer, at) = seen.get(web_url)?;
        (at.elapsed() <= VISIBILITY_TTL).then_some(*answer)
    }

    /// 물어보고 기억한다 — 화면이 기다려도 되는 자리(연결·올리기 직전)에서만
    pub fn check(&self, web_url: &str) -> Option<bool> {
        let answer = is_public_repo(&self.endpoints, web_url);
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(web_url.into(), (answer, Instant::now()));
        answer
    }

    pub fn forget(&self, web_url: &str) {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(web_url);
    }
}

/// 저장소에 이미 무언가 들어 있는가 — 읽지 못한 것을 "비어 있다" 로 읽지 않는다
pub fn remote_has_commits(git: &Git, vault: &Path, url: &str) -> Option<bool> {
    let run = git
        .spawn(vault, &["ls-remote", "--heads", url], &SpawnOpts::default())
        .ok()?;
    Some(!run.stdout.trim().is_empty())
}

/// 올리지 못한 이유 — 문장은 렌더러 사전 `syncMain.*`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PushFailure {
    NotLinked,
    /// 읽기 중심 폴더 — 팀 저장소에 연결하지 않는다
    ReadOnlyFolder,
    NoDefaultBranch,
    PublicRepo,
    /// 빈 저장소가 아니라 연결해 올릴 수 없다
    RepoNotEmpty,
    NotRepoUrl,
    NotFound,
    Login,
    Auth,
    Behind,
    Offline,
    Timeout {
        minutes: u32,
    },
    Failed {
        detail: String,
    },
    /// 올리기 직전 받기가 막았다 — 고르기 대기
    Conflict,
    /// 올리기 직전 받기가 막았다 — 앱이 스스로 풀지 않는 상태
    Stuck,
    /// 올리기 직전 받기가 실패했다
    Sync {
        reason: crate::SyncFailure,
    },
}

/// git push 실패 → 종류
pub fn push_failure(run: &GitFailure) -> PushFailure {
    match run.failure {
        FailureCause::Spawn => {
            return PushFailure::Failed {
                detail: format!(" — {}", run.stderr),
            };
        }
        FailureCause::Timeout => {
            return PushFailure::Timeout {
                minutes: u32::try_from(doki_git::GIT_TIMEOUT.as_secs() / 60).unwrap_or(10),
            };
        }
        _ => {}
    }
    match failure_kind(run) {
        GitFailureKind::NotFound => PushFailure::NotFound,
        GitFailureKind::Login => PushFailure::Login,
        GitFailureKind::Auth => PushFailure::Auth,
        GitFailureKind::Rejected => PushFailure::Behind,
        GitFailureKind::Offline => PushFailure::Offline,
        GitFailureKind::Unknown => PushFailure::Failed {
            detail: doki_git::last_stderr_line(&run.stderr),
        },
    }
}

/// 이 보관함의 `local` 을 팀 저장소의 `remote` 이름으로 올린다 — 내 수정을 팀 확인 요청으로 보낼 때
pub fn push_branch_as(
    git: &Git,
    vault: &Path,
    local: &str,
    remote: &str,
) -> Result<(), PushFailure> {
    if read_remote(git, vault).is_none() {
        return Err(PushFailure::NotLinked);
    }
    let refspec = format!("refs/heads/{local}:refs/heads/{remote}");
    git.spawn(
        vault,
        &["push", "--porcelain", REMOTE, &refspec],
        &SpawnOpts::default(),
    )
    .map(drop)
    .map_err(|run| push_failure(&run))
}

/// 기본 브랜치를 올린다 — 처음 올리는 큰 보관함은 오래 걸려 넉넉히 기다린다(10분)
pub fn push_vault(git: &Git, vault: &Path) -> Result<(), PushFailure> {
    let branch = doki_vault::default_branch_of(git, vault)
        .ok()
        .flatten()
        .ok_or(PushFailure::NoDefaultBranch)?;
    if read_remote(git, vault).is_none() {
        return Err(PushFailure::NotLinked);
    }
    let refspec = format!("refs/heads/{branch}:refs/heads/{branch}");
    git.spawn(
        vault,
        &["push", "--porcelain", "-u", REMOTE, &refspec],
        &SpawnOpts::default(),
    )
    .map(drop)
    .map_err(|run| push_failure(&run))
}
