//! PR 리뷰 보기 — 팀 저장소의 열린 확인 요청(PR) 목록과 한 PR 의 바뀐 파일·hunk 를 앱 로그인 토큰으로 읽는다(grilling Q15).
//! 읽기만 한다(댓글·승인·머지 없음). 파일 경로는 보여 주기만 하고 로컬 파일을 열지 않는다.
//! 큰 PR 은 상한에서 자른다 — 파일 300개, 파일마다 1500줄, 모두 20000줄, 한 줄 2000자. GitHub 이 patch 를 빼는 큰 파일은 too-large.
//! 토큰이 없으면 요청을 보내지 않고 need-login. ui-hangul-ignore: 개발자 주석

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::api::{TIMEOUT, request};
use crate::pulls::api_failure;
use crate::{Endpoints, GithubFailure, Repo};

pub const PULLS_MAX: usize = 50;
pub const FILES_PAGE: usize = 100;
pub const FILES_MAX: usize = 300;
pub const FILE_LINES_MAX: usize = 1500;
pub const TOTAL_LINES_MAX: usize = 20_000;
pub const LINE_CHARS_MAX: usize = 2000;
const PATH_CHARS_MAX: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PullSummary {
    pub number: u32,
    pub title: String,
    pub author: String,
    pub head: String,
    pub base: String,
    pub url: String,
    pub updated_at: String,
    pub draft: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum FileStatus {
    Added,
    Modified,
    Removed,
    Renamed,
}

/// 바뀐 줄을 다 실었는가
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum PatchState {
    Shown,
    /// 상한에서 잘랐다 — 나머지는 GitHub 에서
    Cut,
    /// GitHub 이 줄을 주지 않았다(큰 파일·그림 같은 바이너리)
    TooLarge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum LineKind {
    Add,
    Del,
    Context,
    /// "\ No newline at end of file" 같은 알림
    Note,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
pub struct DiffLine {
    pub kind: LineKind,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
pub struct Hunk {
    pub header: String,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PullFile {
    /// 저장소 안 경로 — 보여 주기만 한다
    pub path: String,
    pub previous_path: Option<String>,
    pub status: FileStatus,
    pub additions: u32,
    pub deletions: u32,
    pub patch: PatchState,
    pub hunks: Vec<Hunk>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PullFiles {
    pub pull: PullSummary,
    pub files: Vec<PullFile>,
    /// GitHub 이 센 바뀐 파일 수 — files 보다 많으면 파일 상한에서 잘랐다
    pub changed_files: u32,
    /// 파일 상한 또는 줄 상한에서 잘랐다
    pub truncated: bool,
}

/// GitHub 저장소 이름으로 쓸 수 있는가 — . · .. 은 주소 경로를 바꾼다
fn plain_repo(repo: &Repo) -> bool {
    let ok = |s: &str| {
        !s.is_empty()
            && s != "."
            && s != ".."
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    ok(&repo.owner) && ok(&repo.repo)
}

fn get(endpoints: &Endpoints, token: Option<&str>, path: &str) -> Result<Value, GithubFailure> {
    let reply = request(endpoints, token, "GET", path, None, TIMEOUT)?;
    if !(200..300).contains(&reply.status) {
        let body = match &reply.body {
            Value::Object(map) => map.clone(),
            _ => Map::new(),
        };
        // 읽기만 하는 길이다 — 401(토큰 만료·취소)은 다시 로그인, 403 은 "보낼 권한" 이 아니라 "볼 권한"
        return Err(match api_failure(reply.status, &body) {
            GithubFailure::NoPushRight { status: 401 } => GithubFailure::NeedLogin,
            GithubFailure::NoPushRight { status } => GithubFailure::NoReadRight { status },
            other => other,
        });
    }
    Ok(reply.body)
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

/// 화면에 보일 글 — 제어 문자를 빼고 상한에서 자른다
fn shown(s: &str, max: usize) -> String {
    let clean: String = s
        .chars()
        .filter(|c| !c.is_control() || *c == '\t')
        .collect();
    if clean.chars().count() > max {
        let mut cut: String = clean.chars().take(max).collect();
        cut.push('…');
        cut
    } else {
        clean
    }
}

fn summary(v: &Value) -> Option<PullSummary> {
    Some(PullSummary {
        number: u32::try_from(v["number"].as_u64()?).ok()?,
        title: shown(&text(&v["title"]), 300),
        author: text(&v["user"]["login"]),
        head: text(&v["head"]["ref"]),
        base: text(&v["base"]["ref"]),
        url: text(&v["html_url"]),
        updated_at: text(&v["updated_at"]),
        draft: v["draft"].as_bool().unwrap_or(false),
    })
}

/// 열린 확인 요청 — 최근에 바뀐 순, 50개까지
pub fn list_pulls(
    endpoints: &Endpoints,
    token: Option<&str>,
    repo: &Repo,
) -> Result<Vec<PullSummary>, GithubFailure> {
    if !plain_repo(repo) {
        return Err(GithubFailure::NotGithubRepo);
    }
    token.ok_or(GithubFailure::NeedLogin)?;
    let path = format!(
        "/repos/{}/{}/pulls?state=open&sort=updated&direction=desc&per_page={PULLS_MAX}",
        repo.owner, repo.repo
    );
    let body = get(endpoints, token, &path)?;
    Ok(body
        .as_array()
        .map(|items| items.iter().filter_map(summary).take(PULLS_MAX).collect())
        .unwrap_or_default())
}

static HUNK_HEAD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@").expect("hunk header"));

/// unified diff patch → hunk. budget 은 남은 줄 수 — 다 쓰면 Cut
pub fn parse_patch(patch: &str, budget: &mut usize) -> (Vec<Hunk>, PatchState) {
    let mut hunks: Vec<Hunk> = Vec::new();
    let mut taken = 0usize;
    let (mut old, mut new) = (0u32, 0u32);
    let raws: Vec<&str> = patch.split('\n').collect();
    let last = raws.len().saturating_sub(1);
    for (at, raw) in raws.iter().enumerate() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(caps) = HUNK_HEAD.captures(line) {
            old = caps[1].parse().unwrap_or(0);
            new = caps[2].parse().unwrap_or(0);
            hunks.push(Hunk {
                header: shown(line, LINE_CHARS_MAX),
                lines: Vec::new(),
            });
            continue;
        }
        let Some(hunk) = hunks.last_mut() else {
            continue;
        };
        let (kind, body) = match line.chars().next() {
            Some('+') => (LineKind::Add, &line[1..]),
            Some('-') => (LineKind::Del, &line[1..]),
            Some(' ') => (LineKind::Context, &line[1..]),
            Some('\\') => (LineKind::Note, line),
            // 앞 공백이 지워진 빈 앞뒤 줄 — 번호가 밀리지 않게 앞뒤 줄로 센다. 맨 끝 빈 줄은 줄이 아니다
            None if at != last => (LineKind::Context, ""),
            _ => continue,
        };
        if taken >= FILE_LINES_MAX || *budget == 0 {
            return (hunks, PatchState::Cut);
        }
        taken += 1;
        *budget -= 1;
        let (o, n) = match kind {
            LineKind::Add => {
                new += 1;
                (None, Some(new - 1))
            }
            LineKind::Del => {
                old += 1;
                (Some(old - 1), None)
            }
            LineKind::Context => {
                old += 1;
                new += 1;
                (Some(old - 1), Some(new - 1))
            }
            LineKind::Note => (None, None),
        };
        hunk.lines.push(DiffLine {
            kind,
            old: o,
            new: n,
            text: shown(body, LINE_CHARS_MAX),
        });
    }
    (hunks, PatchState::Shown)
}

fn file_of(v: &Value, budget: &mut usize) -> PullFile {
    let status = match v["status"].as_str() {
        Some("added") => FileStatus::Added,
        Some("removed") => FileStatus::Removed,
        Some("renamed") => FileStatus::Renamed,
        _ => FileStatus::Modified,
    };
    let (hunks, patch) = match v["patch"].as_str() {
        Some(patch) => parse_patch(patch, budget),
        None => (Vec::new(), PatchState::TooLarge),
    };
    let count = |key: &str| u32::try_from(v[key].as_u64().unwrap_or(0)).unwrap_or(u32::MAX);
    PullFile {
        path: shown(&text(&v["filename"]), PATH_CHARS_MAX),
        previous_path: v["previous_filename"]
            .as_str()
            .map(|p| shown(p, PATH_CHARS_MAX)),
        status,
        additions: count("additions"),
        deletions: count("deletions"),
        patch,
        hunks,
    }
}

/// 한 확인 요청의 바뀐 파일과 줄 — 파일 목록은 100개씩 3쪽까지
pub fn pull_files(
    endpoints: &Endpoints,
    token: Option<&str>,
    repo: &Repo,
    number: u32,
) -> Result<PullFiles, GithubFailure> {
    if !plain_repo(repo) {
        return Err(GithubFailure::NotGithubRepo);
    }
    token.ok_or(GithubFailure::NeedLogin)?;
    let base = format!("/repos/{}/{}/pulls/{number}", repo.owner, repo.repo);
    let meta = get(endpoints, token, &base)?;
    let pull = summary(&meta).ok_or(GithubFailure::NoResult)?;
    let changed_files = u32::try_from(meta["changed_files"].as_u64().unwrap_or(0)).unwrap_or(0);
    let mut raw: Vec<Value> = Vec::new();
    for page in 1..=FILES_MAX / FILES_PAGE {
        let body = get(
            endpoints,
            token,
            &format!("{base}/files?per_page={FILES_PAGE}&page={page}"),
        )?;
        let items = body.as_array().cloned().unwrap_or_default();
        let last = items.len() < FILES_PAGE;
        raw.extend(items);
        if last {
            break;
        }
    }
    raw.truncate(FILES_MAX);
    let mut budget = TOTAL_LINES_MAX;
    let files: Vec<PullFile> = raw.iter().map(|v| file_of(v, &mut budget)).collect();
    let truncated = files.len() < changed_files as usize
        || (raw.len() == FILES_MAX && changed_files == 0)
        || files.iter().any(|f| f.patch == PatchState::Cut);
    Ok(PullFiles {
        pull,
        files,
        changed_files,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_lines_get_numbers_and_kinds() {
        let mut budget = 100;
        let (hunks, state) = parse_patch(
            "@@ -1,3 +1,4 @@ title\n a\n-b\n+B\n+c\n d\n\\ No newline at end of file",
            &mut budget,
        );
        assert_eq!(state, PatchState::Shown);
        assert_eq!(hunks.len(), 1);
        let got: Vec<(LineKind, Option<u32>, Option<u32>, &str)> = hunks[0]
            .lines
            .iter()
            .map(|l| (l.kind, l.old, l.new, l.text.as_str()))
            .collect();
        assert_eq!(
            got,
            vec![
                (LineKind::Context, Some(1), Some(1), "a"),
                (LineKind::Del, Some(2), None, "b"),
                (LineKind::Add, None, Some(2), "B"),
                (LineKind::Add, None, Some(3), "c"),
                (LineKind::Context, Some(3), Some(4), "d"),
                (LineKind::Note, None, None, "\\ No newline at end of file"),
            ]
        );
        assert_eq!(budget, 94);
    }

    #[test]
    fn an_emptied_context_line_keeps_the_numbers() {
        let mut budget = 100;
        let (hunks, _) = parse_patch("@@ -1,3 +1,3 @@\n a\n\n-b\n+c\n", &mut budget);
        let got: Vec<(LineKind, Option<u32>, Option<u32>)> = hunks[0]
            .lines
            .iter()
            .map(|l| (l.kind, l.old, l.new))
            .collect();
        assert_eq!(
            got,
            vec![
                (LineKind::Context, Some(1), Some(1)),
                (LineKind::Context, Some(2), Some(2)),
                (LineKind::Del, Some(3), None),
                (LineKind::Add, None, Some(3)),
            ]
        );
    }

    #[test]
    fn dotted_repo_names_are_refused() {
        for (owner, repo) in [
            ("team", ".."),
            ("..", "x"),
            ("team", "."),
            ("a/b", "c"),
            ("t", ""),
        ] {
            assert!(
                !plain_repo(&Repo {
                    owner: owner.into(),
                    repo: repo.into()
                }),
                "{owner}/{repo}"
            );
        }
        assert!(plain_repo(&Repo {
            owner: "team".into(),
            repo: "vault.v2".into()
        }));
    }
}
