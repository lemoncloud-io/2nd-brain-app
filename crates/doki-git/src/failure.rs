//! git 실패 판정 — 세 창구(올리기·가져오기·받기)가 같은 표를 쓰고 할 일 문장은 화면이 각자 쓴다(Electron 판 `git-failure.ts`).
//! ui-hangul-ignore: 개발자 주석

use crate::FailureCause;
use crate::GitFailure;

/// login = 로그인하지 않아 띄우지 않았다 · auth = 로그인은 있는데 GitHub 가 받지 않았다(토큰이 풀렸다)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitFailureKind {
    Login,
    Auth,
    NotFound,
    Offline,
    Rejected,
    Unknown,
}

impl GitFailureKind {
    /// 렌더러 사전 키와 같은 이름(`'not-found'` 등)
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Login => "login",
            Self::Auth => "auth",
            Self::NotFound => "not-found",
            Self::Offline => "offline",
            Self::Rejected => "rejected",
            Self::Unknown => "unknown",
        }
    }
}

// 앞선 종류가 이긴다 — 순서가 판정이다. 소문자로 맞춘 stderr 에서 부분 문자열로 찾는다
const PATTERNS: &[(GitFailureKind, &[&str])] = &[
    (
        GitFailureKind::Auth,
        &[
            "authentication failed",
            "could not read username",
            "terminal prompts disabled",
        ],
    ),
    // `push --porcelain` 은 `[rejected]` 를 stdout 에 쓴다 — stderr 에는 hint 의 "Updates were rejected" 만 남는다
    (
        GitFailureKind::Rejected,
        &[
            "[rejected]",
            "non-fast-forward",
            "fetch first",
            "updates were rejected",
        ],
    ),
    (
        GitFailureKind::Offline,
        &[
            "could not resolve host",
            "unable to access",
            "timed out",
            "connection refused",
            "could not read from remote repository",
        ],
    ),
    // 권한 거부는 "없는 저장소" 와 같은 말로 답한다 — 남의 비공개 저장소는 로그인해도 404 로 보인다
    (
        GitFailureKind::NotFound,
        &[
            "repository not found",
            "does not appear to be a git repository",
            "does not exist",
            "not found",
            "permission denied",
            "403",
        ],
    ),
];

pub fn classify_git_failure(stderr: &str) -> GitFailureKind {
    let text = stderr.to_lowercase();
    PATTERNS
        .iter()
        .find(|(_, needles)| needles.iter().any(|n| text.contains(n)))
        .map_or(GitFailureKind::Unknown, |(kind, _)| *kind)
}

/// 로그인하지 않아 띄우지도 않은 것(`Login`)은 stderr 를 볼 것도 없다
pub fn failure_kind(run: &GitFailure) -> GitFailureKind {
    match run.failure {
        FailureCause::Login => GitFailureKind::Login,
        _ => classify_git_failure(&run.stderr),
    }
}

/// 판정에 없는 실패는 git 이 한 마지막 말을 그대로 덧붙인다
pub fn last_stderr_line(stderr: &str) -> String {
    match stderr.trim().split('\n').next_back() {
        Some(last) if !last.is_empty() => format!(" — {last}"),
        _ => String::new(),
    }
}
