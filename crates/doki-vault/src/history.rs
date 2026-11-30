//! 문서 기록 — 한 문서의 버전 목록과 그때 글(Electron 판 `doc-history.ts`). 이름이 바뀐 문서도 바뀌기 전까지 따라간다(`--follow`).
//! 누가 썼는지는 커밋에서 가른다: 위키화 작업 브랜치에서 온 커밋·채팅 노트(`note:`)·에이전트 결과(`feat:`)는 AI,
//! 로그인한 내 GitHub noreply 주소는 나, 앱 이름(로그인 전 커밋)은 누군지 모르는 고침, 그 밖은 그 사람 이름.
//! ui-hangul-ignore: 개발자 주석

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::{LazyLock, Mutex, PoisonError};

use doki_git::{APP_EMAIL, APP_NAME, Git, GitError, PAST_APP_NAMES};
use regex::Regex;
use serde::Serialize;
use specta::Type;

use crate::doc::{default_branch_of, ignored_by_git, is_work_branch};
use crate::{is_text_file, is_vault_file};

/// 기록 목록 상한 — 넘으면 오래된 버전을 줄이고 `truncated` 로 알린다
pub const DOC_HISTORY_LIMIT: usize = 200;

const FIELD: char = '\x1f';
/// 승인 화면이 위키화 작업 브랜치를 합칠 때 남기는 제목
const INGEST_MERGE: &str = "^merge: app/ingest-";
/// 합친 위키화가 들여온 커밋 기억 상한 — 머지가 들여온 것은 바뀌지 않는다
const MERGED_INGEST_MAX: usize = 500;

static REV: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{40}$").expect("rev pattern"));
/// 제목으로 아는 AI 커밋 — 채팅이 쓴 노트(`note:`)와 위키화 에이전트의 결과 커밋(`feat:`)
static AI_SUBJECT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(note|feat)(\([^)]*\))?: ").expect("subject pattern"));

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum DocVersionKind {
    Ai,
    Me,
    Person,
    App,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct DocVersion {
    pub rev: String,
    pub kind: DocVersionKind,
    pub author: String,
    /// ISO 8601 작성 시각
    pub date: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DocHistory {
    pub versions: Vec<DocVersion>,
    /// false = 기록을 남기지 않는 문서(git 이 무시하는 파일·git 없는 보관함) — 저장해도 쌓이지 않는다
    pub recorded: bool,
    /// 오래된 버전을 줄였다(`DOC_HISTORY_LIMIT`)
    pub truncated: bool,
    /// 누가 썼는지 일부를 가르지 못했다 — AI 가 쓴 버전이 사람 이름으로 보일 수 있다
    pub labels_partial: bool,
}

/// 기록을 내주는 파일 — 보관함 파일이고 글자 파일
pub fn is_history_file(rel: &str) -> bool {
    is_vault_file(rel) && is_text_file(rel)
}

struct Row {
    version: DocVersion,
    /// 그 커밋에서의 이름(이름이 바뀌기 전 버전은 옛 이름)
    path: String,
    subject: String,
}

fn kind_of(author: &str, email: &str, mine: Option<&str>) -> DocVersionKind {
    if mine == Some(email) {
        return DocVersionKind::Me;
    }
    if (author == APP_NAME || PAST_APP_NAMES.contains(&author)) && email == APP_EMAIL {
        return DocVersionKind::App;
    }
    DocVersionKind::Person
}

fn rows_of(git: &Git, vault: &Path, rel: &str) -> Result<Vec<Row>, GitError> {
    if !vault.join(".git").exists() {
        return Ok(Vec::new());
    }
    let limit = format!("-n{}", DOC_HISTORY_LIMIT + 1);
    let format = format!("--format=%H{FIELD}%an{FIELD}%ae{FIELD}%aI{FIELD}%s");
    let pathspec = format!(":(literal){rel}");
    // -z: 레코드는 `머리\0\n경로\0`
    let out = git.run(
        vault,
        &[
            "log",
            "--follow",
            &limit,
            "--name-only",
            "-z",
            &format,
            "--",
            &pathspec,
        ],
    )?;
    let mine = git.user_email();
    let mut rows: Vec<Row> = Vec::new();
    for token in out.split('\0') {
        if let Some(path) = token.strip_prefix('\n') {
            if let Some(last) = rows.last_mut() {
                last.path = path.to_string();
            }
            continue;
        }
        if token.is_empty() {
            continue;
        }
        let mut fields = token.splitn(5, FIELD);
        let rev = fields.next().unwrap_or_default().to_string();
        let author = fields.next().unwrap_or_default().to_string();
        let email = fields.next().unwrap_or_default();
        let date = fields.next().unwrap_or_default().to_string();
        let subject = fields.next().unwrap_or_default().to_string();
        rows.push(Row {
            version: DocVersion {
                kind: kind_of(&author, email, mine.as_deref()),
                rev,
                author,
                date,
            },
            path: rel.to_string(),
            subject,
        });
    }
    Ok(rows)
}

/// 머지 sha → 그 머지가 들여온 커밋. 넣은 순서로 오래된 것부터 버린다
#[derive(Default)]
struct MergedIngest {
    order: VecDeque<String>,
    brought: HashMap<String, Vec<String>>,
}

static MERGED: LazyLock<Mutex<MergedIngest>> = LazyLock::new(Mutex::default);

fn rev_list(git: &Git, vault: &Path, range: &str) -> Result<Vec<String>, GitError> {
    Ok(git
        .run(vault, &["rev-list", "--no-merges", range])?
        .lines()
        .filter(|rev| !rev.is_empty())
        .map(str::to_string)
        .collect())
}

/// 위키화 작업 브랜치에서 온 커밋 — 합친 것과, 지금 서 있는 아직 승인 안 된 작업 브랜치의 것
fn ingest_commits(git: &Git, vault: &Path, since: &str) -> Result<HashSet<String>, GitError> {
    let mut found = HashSet::new();
    let grep = format!("--grep={INGEST_MERGE}");
    let since = format!("--since={since}");
    let merges = git.run(
        vault,
        &["log", "--merges", "-E", &grep, &since, "--format=%H %P"],
    )?;
    for line in merges.lines() {
        let mut parts = line.split_whitespace();
        let (Some(merge), Some(first), Some(second)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let cached = MERGED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .brought
            .get(merge)
            .cloned();
        let brought = match cached {
            Some(brought) => brought,
            None => {
                let brought = rev_list(git, vault, &format!("{first}..{second}"))?;
                let mut cache = MERGED.lock().unwrap_or_else(PoisonError::into_inner);
                if cache.order.len() >= MERGED_INGEST_MAX
                    && let Some(oldest) = cache.order.pop_front()
                {
                    cache.brought.remove(&oldest);
                }
                cache.order.push_back(merge.to_string());
                cache.brought.insert(merge.to_string(), brought.clone());
                brought
            }
        };
        found.extend(brought);
    }
    let current = git.run(vault, &["branch", "--show-current"])?;
    if is_work_branch(current.trim())
        && let Some(base) = default_branch_of(git, vault)?
    {
        found.extend(rev_list(git, vault, &format!("{base}..HEAD"))?);
    }
    Ok(found)
}

/// 새것부터 버전 목록. 누가 썼는지 가르는 데 실패해도 목록은 준다 — 제목으로 아는 AI 커밋만 AI 로 두고 `labels_partial`
pub fn doc_history(git: &Git, vault: &Path, rel: &str) -> Result<DocHistory, GitError> {
    if !vault.join(".git").exists() || ignored_by_git(git, vault, rel)? {
        return Ok(DocHistory {
            versions: Vec::new(),
            recorded: false,
            truncated: false,
            labels_partial: false,
        });
    }
    let mut rows = rows_of(git, vault, rel)?;
    let truncated = rows.len() > DOC_HISTORY_LIMIT;
    rows.truncate(DOC_HISTORY_LIMIT);
    let mut ingest = HashSet::new();
    let mut labels_partial = false;
    if let Some(oldest) = rows.last() {
        match ingest_commits(git, vault, &oldest.version.date) {
            Ok(found) => ingest = found,
            Err(err) => {
                eprintln!("[doki-vault] could not classify wikify commits for {rel}: {err}");
                labels_partial = true;
            }
        }
    }
    let versions = rows
        .into_iter()
        .map(|row| {
            let mut version = row.version;
            if ingest.contains(&version.rev) || AI_SUBJECT.is_match(&row.subject) {
                version.kind = DocVersionKind::Ai;
            }
            version
        })
        .collect();
    Ok(DocHistory {
        versions,
        recorded: true,
        truncated,
        labels_partial,
    })
}

/// 그 버전의 글 — 이 문서의 기록에 있는 커밋만 받고, 경로는 그 커밋에서의 이름을 기록에서 찾는다(받은 경로로 `git show` 하지 않는다).
/// 그때 이름이 기록을 내주지 않는 자리(숨김 폴더 등)였으면 주지 않는다. 없으면 None
pub fn doc_at(git: &Git, vault: &Path, rel: &str, rev: &str) -> Result<Option<String>, GitError> {
    if !REV.is_match(rev) {
        return Ok(None);
    }
    let Some(row) = rows_of(git, vault, rel)?
        .into_iter()
        .find(|row| row.version.rev == rev)
    else {
        return Ok(None);
    };
    if !is_history_file(&row.path) {
        return Ok(None);
    }
    let object = format!("{rev}:{}", row.path);
    Ok(Some(git.run(vault, &["show", &object])?))
}
