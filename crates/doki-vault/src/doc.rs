//! 문서 읽기·편집 저장 — 저장은 지금 줄기에 `edit: <slug>` 커밋 하나(Electron 판 `WikiService.read·write·writeText`).
//! 거절은 사유 종류로 돌려주고 문구는 화면이 사전으로 만든다. ui-hangul-ignore: 개발자 주석

use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use doki_git::{Git, GitError};
use regex::Regex;
use serde::Serialize;
use sha2::{Digest, Sha256};
use specta::Type;

use crate::open::{VaultKind, vault_kind_of};
use crate::path::{is_vault_file, posix_rel, resolve_in_vault};
use crate::{FileKind, file_kind};

/// 위키화 에이전트가 도는 동안 남기는 잠금 파일(`cli-process.ts` `INGEST_LOCK`)
pub const INGEST_LOCK: &str = ".locks/vault-ingest.lock";

const DEFAULT_BRANCHES: &[&str] = &["main", "master"];
const ATTACHMENTS_DIR: &str = "attachments";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct DocText {
    pub text: String,
    /// sha256(text) — 편집 충돌 검사용
    pub hash: String,
}

pub fn sha256_hex(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn is_markdown_file(rel: &str) -> bool {
    is_vault_file(rel) && rel.to_lowercase().ends_with(".md")
}

/// 보관함 md 문서 — 입력이 아닌 해석된 경로로 판정한다(`wiki/../INDEX.md` 우회 차단). 못 읽으면 None
pub fn read_doc(vault: &Path, rel: &str) -> Option<DocText> {
    let full = resolve_in_vault(vault, rel)?;
    let normalized = posix_rel(vault, &full)?;
    // 폴더·FIFO 는 문서가 아니다 — FIFO 를 읽으면 영영 선다
    if !is_markdown_file(&normalized) || !full.is_file() {
        return None;
    }
    let bytes = fs::read(&full).ok()?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Some(DocText {
        hash: sha256_hex(&text),
        text,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocKind {
    /// `writeWikiPage` — md 만, 건 첨부를 같은 커밋에
    Markdown,
    /// `writeTextFile` — 글자·코드 파일만
    Text,
}

/// 보관함을 쓰는 활동 — 그동안 편집 저장을 받지 않는다(`vaultActivity.editLock`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum EditLock {
    Ingest,
    Finalize,
    Note,
}

/// 저장을 거절한 사유 — 화면 사전의 키와 하나씩 맞는다
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteRefusal {
    BadPath,
    MdOnly,
    TextOnly,
    Locked(EditLock),
    IngestBusy,
    NoDefaultBranch,
    /// 승인을 기다리는 위키화 작업 브랜치 위
    DraftPending,
    /// 기본 줄기가 아닌 다른 브랜치(팀이 확인 중인 작업) 위
    TeamPending,
    ConflictPending,
    MidMerge,
    FileGone,
    FileChanged,
}

#[derive(Debug)]
pub enum WriteError {
    Refused(WriteRefusal),
    /// 파일·git 실패 — 원문은 "자세히" 에
    Failed(String),
}

impl From<GitError> for WriteError {
    fn from(err: GitError) -> Self {
        Self::Failed(err.to_string())
    }
}

impl From<std::io::Error> for WriteError {
    fn from(err: std::io::Error) -> Self {
        Self::Failed(err.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteOk {
    /// 저장한 글의 sha256 — 편집기의 다음 저장 기준
    pub hash: String,
    /// 만든 커밋 — 내용이 같았거나 기록하지 않는 파일이면 None
    pub commit: Option<String>,
    pub base_commit: Option<String>,
}

const WORK_BRANCH: &str = r"^app/ingest-\d{4}-\d{2}-\d{2}(-\d+)?$";
static WORK_BRANCH_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(WORK_BRANCH).expect("valid work-branch pattern"));

pub fn is_work_branch(name: &str) -> bool {
    WORK_BRANCH_RE.is_match(name)
}

/// `rev-parse --verify --quiet` 는 브랜치가 없을 때만 1 — 그 밖은 원인 그대로
fn has_branch(git: &Git, vault: &Path, name: &str) -> Result<bool, GitError> {
    let reference = format!("refs/heads/{name}");
    match git.run(vault, &["rev-parse", "--verify", "--quiet", &reference]) {
        Ok(_) => Ok(true),
        Err(GitError::Failed { code: Some(1), .. }) => Ok(false),
        Err(err) => Err(err),
    }
}

pub fn default_branch_of(git: &Git, vault: &Path) -> Result<Option<&'static str>, GitError> {
    for name in DEFAULT_BRANCHES {
        if has_branch(git, vault, name)? {
            return Ok(Some(name));
        }
    }
    Ok(None)
}

/// `git check-ignore` — 0 = 무시, 1 = 추적 대상. 인자는 pathspec 이 아니라 경로 이름이라 `*`·`?` 가 그대로 간다
/// (`--literal-pathspecs` 를 주면 git 이 "pathspec magic not supported" 로 거절한다)
pub(crate) fn ignored_by_git(git: &Git, vault: &Path, rel: &str) -> Result<bool, GitError> {
    match git.run(vault, &["check-ignore", "-q", "--", rel]) {
        Ok(_) => Ok(true),
        Err(GitError::Failed { code: Some(1), .. }) => Ok(false),
        Err(err) => Err(err),
    }
}

/// 지금 커밋하면 안 되는 상태 — 고르기를 기다리는 충돌·멈춘 병합(`commitBlockedReason`)
pub fn commit_blocked(git: &Git, vault: &Path) -> Result<Option<WriteRefusal>, GitError> {
    // git 기록이 없는 보관함에서는 물을 수 없다 — 그때는 기다리는 충돌도 없다
    let conflicts = git
        .run(vault, &["diff", "--name-only", "--diff-filter=U"])
        .unwrap_or_default();
    if !conflicts.trim().is_empty() {
        return Ok(Some(WriteRefusal::ConflictPending));
    }
    let git_dir = git.run(vault, &["rev-parse", "--absolute-git-dir"])?;
    let git_dir = Path::new(git_dir.trim());
    let mid = [
        "rebase-merge",
        "rebase-apply",
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
    ]
    .iter()
    .any(|name| git_dir.join(name).exists());
    Ok(mid.then_some(WriteRefusal::MidMerge))
}

static EMBED_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"!\[\[([^\[\]|#]+)(?:[|#][^\[\]]*)?\]\]|!\[[^\]]*\]\(([^)\s]+)\)")
        .expect("valid embed pattern")
});

/// 글이 건 `attachments/` 파일 중 실제로 있는 것 — 저장 커밋에 같이 싣는다(글만 올라가면 팀 쪽에서 그림이 깨진다)
fn referenced_attachments(vault: &Path, text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for caps in EMBED_RE.captures_iter(text) {
        let raw = caps
            .get(1)
            .or_else(|| caps.get(2))
            .map_or("", |m| m.as_str())
            .trim();
        // 사람이 쓴 주소는 깨져 있을 수 있다 — 풀지 못하면 원문 그대로 본다
        let target = percent_encoding::percent_decode_str(raw)
            .decode_utf8()
            .map_or_else(|_| raw.to_string(), |s| s.into_owned());
        if !target.starts_with(&format!("{ATTACHMENTS_DIR}/")) || target.contains("..") {
            continue;
        }
        if vault.join(&target).exists() && !found.contains(&target) {
            found.push(target);
        }
    }
    found
}

/// 편집 저장. 거절 순서: 경로 → 종류 → 잠금(활동·lock 파일) → 줄기 → 파일 없음 → hash 불일치.
/// 내용이 디스크와 같으면 커밋 없이 성공. git 이 무시하는 파일·기록 없는 보관함·generic 폴더는 커밋 없이 저장만 한다
pub fn write_doc(
    git: &Git,
    vault: &Path,
    rel: &str,
    text: &str,
    base_hash: &str,
    kind: DocKind,
    lock: Option<EditLock>,
) -> Result<WriteOk, WriteError> {
    use WriteError::Refused;
    let full = resolve_in_vault(vault, rel).ok_or(Refused(WriteRefusal::BadPath))?;
    let normalized = posix_rel(vault, &full).ok_or(Refused(WriteRefusal::BadPath))?;
    match kind {
        DocKind::Markdown if !is_markdown_file(&normalized) => {
            return Err(Refused(WriteRefusal::MdOnly));
        }
        DocKind::Text if !matches!(file_kind(&normalized), FileKind::Text | FileKind::Code) => {
            return Err(Refused(WriteRefusal::TextOnly));
        }
        _ => {}
    }
    if let Some(lock) = lock {
        return Err(Refused(WriteRefusal::Locked(lock)));
    }
    if vault.join(INGEST_LOCK).exists() {
        return Err(Refused(WriteRefusal::IngestBusy));
    }
    let repo = vault.join(".git").exists();
    // generic 폴더는 커밋하지 않으므로 줄기 상태와 무관하다 — hash 검사는 그대로
    let generic = vault_kind_of(vault) == Some(VaultKind::Generic);
    let tracked = repo && !generic;
    if tracked {
        if default_branch_of(git, vault)?.is_none() {
            return Err(Refused(WriteRefusal::NoDefaultBranch));
        }
        let current = git.run(vault, &["branch", "--show-current"])?;
        let current = current.trim();
        if is_work_branch(current) {
            return Err(Refused(WriteRefusal::DraftPending));
        }
        if current.is_empty() {
            return Err(Refused(WriteRefusal::TeamPending));
        }
        // 파일을 쓰기 전에 본다 — 써 놓고 커밋이 실패하면 충돌 표식째 고르기가 끝난 것으로 남는다
        if let Some(blocked) = commit_blocked(git, vault)? {
            return Err(Refused(blocked));
        }
    }
    if !full.is_file() {
        return Err(Refused(WriteRefusal::FileGone));
    }
    let disk = String::from_utf8_lossy(&fs::read(&full)?).into_owned();
    let base_commit = if tracked {
        Some(git.run(vault, &["rev-parse", "HEAD"])?.trim().to_string())
    } else {
        None
    };
    if sha256_hex(&disk) != base_hash {
        return Err(Refused(WriteRefusal::FileChanged));
    }
    let hash = sha256_hex(text);
    if disk == text {
        return Ok(WriteOk {
            hash,
            commit: None,
            base_commit,
        });
    }
    // 무시 여부를 먼저 본다 — 써 놓고 판정이 실패하면 "저장 못 함" 인데 디스크는 바뀐 상태가 된다
    let commitless = !tracked || ignored_by_git(git, vault, &normalized)?;
    fs::write(&full, text)?;
    if commitless {
        return Ok(WriteOk {
            hash,
            commit: None,
            base_commit,
        });
    }
    let name = normalized.rsplit('/').next().unwrap_or(&normalized);
    let slug = match kind {
        DocKind::Markdown => strip_suffix_ci(name, ".md"),
        // 옛 판 `replace(/\.[^.]+$/, '')` 그대로 — `a.` 는 그대로, `.env` 는 빈 이름
        DocKind::Text => name
            .rfind('.')
            .filter(|i| i + 1 < name.len())
            .map_or(name, |i| &name[..i]),
    };
    let mut paths = vec![normalized.clone()];
    if kind == DocKind::Markdown {
        for attachment in referenced_attachments(vault, text) {
            if !ignored_by_git(git, vault, &attachment)? {
                paths.push(attachment);
            }
        }
    }
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    let mut add = vec!["--literal-pathspecs", "add", "--"];
    add.extend(&paths);
    git.run(vault, &add)?;
    commit_paths(git, vault, &paths, &format!("edit: {slug}"))?;
    let head = git.run(vault, &["rev-parse", "HEAD"])?.trim().to_string();
    Ok(WriteOk {
        hash,
        commit: Some(head),
        base_commit,
    })
}

/// 트리 편집(이름 바꾸기·옮기기·휴지통)을 `edit:` 커밋 하나로 남긴다 — 자동 저장(`save:`)은 git 이 이미 아는 파일만 보아
/// 새 자리의 파일을 빠뜨린다(옛 자리 삭제만 남아 기록에서 문서가 사라진 것처럼 보인다).
/// 무시하는 경로(`private/` 등)·git 이 모르는 경로는 건너뛴다. 남길 것이 없거나 지금 커밋할 수 없으면(충돌 대기) false
pub fn commit_tree_change(
    git: &Git,
    vault: &Path,
    paths: &[&str],
    message: &str,
) -> Result<bool, GitError> {
    if commit_blocked(git, vault)?.is_some() {
        return Ok(false);
    }
    let mut keep: Vec<&str> = Vec::new();
    for rel in paths {
        let tracked = !git
            .run(vault, &["--literal-pathspecs", "ls-files", "-z", "--", rel])?
            .is_empty();
        if tracked || (vault.join(rel).exists() && !ignored_by_git(git, vault, rel)?) {
            keep.push(rel);
        }
    }
    if keep.is_empty() {
        return Ok(false);
    }
    let mut add = vec!["--literal-pathspecs", "add", "-A", "--"];
    add.extend(&keep);
    git.run(vault, &add)?;
    let mut staged = vec!["--literal-pathspecs", "diff", "--cached", "--quiet", "--"];
    staged.extend(&keep);
    match git.run(vault, &staged) {
        Ok(_) => return Ok(false),
        Err(GitError::Failed { code: Some(1), .. }) => {}
        Err(err) => return Err(err),
    }
    commit_paths(git, vault, &keep, message)?;
    Ok(true)
}

/// 앱 작성자로 그 경로들만 커밋한다 — 다른 곳에 담아 둔 변경은 건드리지 않는다
fn commit_paths(git: &Git, vault: &Path, paths: &[&str], message: &str) -> Result<(), GitError> {
    let identity = git.identity();
    let mut commit: Vec<&str> = vec!["--literal-pathspecs"];
    commit.extend(identity.iter().map(String::as_str));
    commit.extend(["commit", "-q", "-m", message, "--"]);
    commit.extend(paths);
    git.run(vault, &commit)?;
    Ok(())
}

fn strip_suffix_ci<'a>(name: &'a str, suffix: &str) -> &'a str {
    if name.len() >= suffix.len() && name[name.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
    {
        &name[..name.len() - suffix.len()]
    } else {
        name
    }
}
