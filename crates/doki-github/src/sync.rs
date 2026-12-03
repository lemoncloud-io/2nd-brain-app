//! 팀 변경 받기 — 앱이 알아서 받고(시작·보관함 전환·올리기 직전) 사람이 버튼으로도 받는다(Electron 판 `vault/sync-service.ts`).
//! git 어휘는 이 파일 밖으로 나가지 않는다: 화면은 "팀 변경 N건" 과 충돌 파일 목록만 본다.
//! 받기 전 저장 안 한 편집은 `save:` 커밋으로 먼저 남기고(덮지 않는다), 승인 대기 중인 위키화 브랜치는 건드리지 않는다.
//! ui-hangul-ignore: 개발자 주석

use std::fs;
use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

use doki_git::{
    FailureCause, Git, GitError, GitFailure, GitFailureKind, SpawnOpts, failure_kind,
    is_github_https, last_stderr_line,
};
use doki_vault::{INGEST_LOCK, default_branch_of, is_work_branch};
use regex::Regex;
use serde::{Deserialize, Serialize};

mod restore;

pub use restore::{RestoreOutcome, RestoreRefusal, restore_vault};

use crate::remote::{REMOTE, read_remote};
use crate::share::SharedReview;

/// 받지 않고 지나간 사유 — signed-out = GitHub 저장소에 연결돼 있는데 앱 로그인이 없다 · review-pending = 승인 대기 중인 위키화 ·
/// busy = 위키화·확정이 보관함을 쓰는 중 · stuck = 브랜치 밖·되감기 중처럼 앱이 스스로 풀지 않는 상태 ·
/// switch-blocked = 팀 최신으로 옮기려는데 새 파일이 막는다
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum SyncSkip {
    NoRemote,
    SignedOut,
    ReviewPending,
    Busy,
    Stuck,
    SwitchBlocked,
}

/// 받기가 팀 것에 맞춘 길 — 앞으로 감기·되감기·합치기
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum Via {
    Forward,
    Rewind,
    Merge,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Received {
    pub received: u32,
    pub conflicts: Vec<String>,
    pub skipped: Option<SyncSkip>,
    /// 기본 줄기가 아닌 곳에 남아 있으면 그 이름
    pub held: Option<String>,
    pub via: Option<Via>,
}

fn done(
    received: u32,
    conflicts: Vec<String>,
    held: Option<String>,
    skipped: Option<SyncSkip>,
    via: Option<Via>,
) -> Received {
    Received {
        received,
        conflicts,
        skipped,
        held,
        via,
    }
}

/// 받지 못한 이유 — 문장은 렌더러 사전 `syncMain.*`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SyncFailure {
    FetchLogin,
    LoginExpired,
    FetchNotFound,
    FetchOffline,
    FetchTimeout,
    FetchFailed {
        detail: String,
    },
    MergeFailed,
    SwitchFailed,
    /// 예상하지 못한 git 실패 — 원문
    Failed {
        detail: String,
    },
}

/// git fetch 실패 → 종류
pub fn fetch_failed(run: &GitFailure) -> SyncFailure {
    match run.failure {
        FailureCause::Timeout => return SyncFailure::FetchTimeout,
        FailureCause::Spawn => {
            return SyncFailure::FetchFailed {
                detail: format!(" — {}", run.stderr),
            };
        }
        _ => {}
    }
    match failure_kind(run) {
        GitFailureKind::Login => SyncFailure::FetchLogin,
        GitFailureKind::Auth => SyncFailure::LoginExpired,
        GitFailureKind::NotFound => SyncFailure::FetchNotFound,
        GitFailureKind::Offline => SyncFailure::FetchOffline,
        _ => SyncFailure::FetchFailed {
            detail: last_stderr_line(&run.stderr),
        },
    }
}

/// 멈춘 이유 — 사람에게 갈 실패와 예상 밖 git 오류
enum Stop {
    Failure(SyncFailure),
    Git(GitError),
}

impl From<GitError> for Stop {
    fn from(err: GitError) -> Self {
        Self::Git(err)
    }
}

impl From<doki_ingest::Oops> for Stop {
    fn from(err: doki_ingest::Oops) -> Self {
        Self::Failure(SyncFailure::Failed { detail: err.0 })
    }
}

type Step<T> = Result<T, Stop>;

/// 원격에 그 브랜치가 없다는 git 의 말
static NO_REMOTE_REF: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)couldn't find remote ref").expect("pattern"));
/// 앱이 사람 대신 남긴 커밋 — 편집 저장(`edit:`)·받기 전 자동 저장(`save:`)·대화가 쓴 노트(`note:`)
static APP_COMMIT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(edit|save|note): ").expect("pattern"));

fn lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

fn zero_split(text: &str) -> Vec<String> {
    text.split('\0')
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

/// git 이 exit 1 로 "아니다" 라고 답하는 질문 — 그 밖의 실패는 그대로
fn answers(git: &Git, vault: &Path, args: &[&str]) -> Result<bool, GitError> {
    match git.run(vault, args) {
        Ok(_) => Ok(true),
        Err(GitError::Failed { code: Some(1), .. }) => Ok(false),
        Err(err) => Err(err),
    }
}

fn count(git: &Git, vault: &Path, range: &str) -> Result<u32, GitError> {
    let out = git.run(vault, &["rev-list", "--count", range])?;
    Ok(lines(&out)
        .first()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0))
}

fn with_identity<'a>(identity: &'a [String], args: &[&'a str]) -> Vec<&'a str> {
    let mut full: Vec<&str> = identity.iter().map(String::as_str).collect();
    full.extend_from_slice(args);
    full
}

/// 고르기를 기다리는 파일 — git 기록이 없는 보관함에서는 물을 수 없다(그때는 기다리는 충돌도 없다)
pub fn pending_conflicts(git: &Git, vault: &Path) -> Vec<String> {
    git.run(vault, &["diff", "--name-only", "--diff-filter=U"])
        .map(|out| lines(&out))
        .unwrap_or_default()
}

/// 되감기·병합이 멈춘 채 남아 있나 — 충돌 고르기는 앞에서 따로 잡는다
pub fn mid_operation(git: &Git, vault: &Path) -> Result<bool, GitError> {
    let dir = git.run(vault, &["rev-parse", "--absolute-git-dir"])?;
    let dir = Path::new(dir.trim());
    Ok([
        "rebase-merge",
        "rebase-apply",
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
    ]
    .iter()
    .any(|name| dir.join(name).exists()))
}

/// 지금 앱이 커밋하면 안 되는 상태 — 고르기를 기다리는 충돌·멈춘 병합
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum CommitBlocked {
    ConflictPending,
    MidMerge,
}

pub fn commit_blocked(git: &Git, vault: &Path) -> Result<Option<CommitBlocked>, GitError> {
    if !pending_conflicts(git, vault).is_empty() {
        return Ok(Some(CommitBlocked::ConflictPending));
    }
    if mid_operation(git, vault)? {
        return Ok(Some(CommitBlocked::MidMerge));
    }
    Ok(None)
}

fn locked_by_ingest(vault: &Path) -> bool {
    vault.join(INGEST_LOCK).exists()
}

fn merge_from(git: &Git, vault: &Path, source: &str) -> Step<Vec<String>> {
    let identity = git.identity();
    match git.run(
        vault,
        &with_identity(&identity, &["merge", "--no-edit", source]),
    ) {
        Ok(_) => Ok(Vec::new()),
        Err(err) => {
            let conflicts = pending_conflicts(git, vault);
            if !conflicts.is_empty() {
                return Ok(conflicts);
            }
            eprintln!("[doki] team merge failed from {source}: {err}");
            Err(Stop::Failure(SyncFailure::MergeFailed))
        }
    }
}

/// 추적 중 파일이 깨끗한가 — 되감기 직전 판정. Obsidian 은 다른 프로세스라 매번 다시 본다
fn tracked_clean(git: &Git, vault: &Path) -> Result<bool, GitError> {
    Ok(git
        .run(vault, &["status", "--porcelain", "--untracked-files=no"])?
        .trim()
        .is_empty())
}

/// `branch` 의 작업이 이미 `target`(대개 `origin/main`)에 들어갔나 — 팀은 squash 로도 머지해 커밋이 아니라 내용을 본다.
/// ① 자기 커밋이 없으면 들어간 것 ② 건드린 경로가 `target` 과 같으면 들어간 것 ③ 그대로 들어간 뒤 팀이 더 고친 경우는 patch-id
pub fn landed_in(git: &Git, vault: &Path, branch: &str, target: &str) -> Result<bool, GitError> {
    let base = match git.run(vault, &["merge-base", target, branch]) {
        Ok(out) => out.trim().to_string(),
        // exit 1 = 공통 조상이 없다(다른 기록)
        Err(GitError::Failed { code: Some(1), .. }) => return Ok(false),
        Err(err) => return Err(err),
    };
    if count(git, vault, &format!("{base}..{branch}"))? == 0 {
        return Ok(true);
    }
    let touched = zero_split(&git.run(
        vault,
        &["diff", "-z", "--name-only", "--no-renames", &base, branch],
    )?);
    if touched.is_empty() {
        return Ok(true);
    }
    let mut args = vec![
        "--literal-pathspecs",
        "diff",
        "--quiet",
        target,
        branch,
        "--",
    ];
    args.extend(touched.iter().map(String::as_str));
    if answers(git, vault, &args)? {
        return Ok(true);
    }
    let marks = lines(&git.run(vault, &["cherry", target, branch])?);
    Ok(!marks.is_empty() && marks.iter().all(|m| m.starts_with('-')))
}

/// `branch` 에만 있고 `target` 에 아직 없는 커밋(오래된 것부터, 병합 제외) — carry = 앱 커밋, foreign = 다른 도구가 만든 것
pub fn stranded_commits(
    git: &Git,
    vault: &Path,
    branch: &str,
    target: &str,
) -> Result<(Vec<String>, Vec<String>), GitError> {
    let range = format!("{target}...{branch}");
    let out = git.run(
        vault,
        &[
            "log",
            "--cherry-pick",
            "--right-only",
            "--no-merges",
            "--reverse",
            "--format=%H%x09%s",
            &range,
        ],
    )?;
    let mut carry = Vec::new();
    let mut foreign = Vec::new();
    for line in out.lines().filter(|l| !l.is_empty()) {
        let (hash, subject) = line.split_once('\t').unwrap_or((line, ""));
        if APP_COMMIT.is_match(subject) {
            carry.push(hash.to_string());
        } else {
            foreign.push(hash.to_string());
        }
    }
    Ok((carry, foreign))
}

/// 다른 도구가 만든 작업이 팀에 들어갔나 — 앱이 그 위에 자동 저장한 커밋은 따지지 않는다(챙겨 가면 된다)
pub fn foreign_landed(
    git: &Git,
    vault: &Path,
    foreign: &[String],
    target: &str,
) -> Result<bool, GitError> {
    match foreign.last() {
        None => Ok(true),
        Some(last) => landed_in(git, vault, last, target),
    }
}

/// 기본 줄기에서 받는다 — 내 커밋이 전부 squash 로 팀에 들어갔으면 충돌로 올리지 않고 팀 것에 맞춘다
fn receive_on_default(git: &Git, vault: &Path, branch: &str) -> Step<Received> {
    let upstream = format!("{REMOTE}/{branch}");
    let received = count(git, vault, &format!("{branch}..{upstream}"))?;
    if received == 0 {
        return Ok(done(0, vec![], None, None, None));
    }
    // 되감기는 내 커밋이 있고 그 내용이 전부 팀에 있을 때만 — 자동 저장한 편집은 팀에 없으므로 여기로 오지 않는다
    let ahead = count(git, vault, &format!("{upstream}..{branch}"))?;
    let rewindable =
        ahead > 0 && landed_in(git, vault, branch, &upstream)? && tracked_clean(git, vault)?;
    // 되감기 직전 재확인 — 판정과 reset 사이 Obsidian 쓰기를 거른다
    if rewindable && tracked_clean(git, vault)? {
        git.run(vault, &["reset", "--hard", &upstream])?;
        return Ok(done(received, vec![], None, None, Some(Via::Rewind)));
    }
    if replay_past_landed(git, vault, branch, &upstream)? {
        return Ok(done(received, vec![], None, None, Some(Via::Rewind)));
    }
    let conflicts = merge_from(git, vault, &upstream)?;
    // 내 커밋이 없으면 git 은 앞으로 감기만 한다
    let via = if ahead > 0 { Via::Merge } else { Via::Forward };
    Ok(done(received, conflicts, None, None, Some(via)))
}

/// 앱이 팀에 올린 요청(`app/…`) 중 팀에 이미 들어간 가장 나중 것 — 그 뒤에 아직 팀 확인 중인 요청이 얹혀 있으면 None
fn landed_request(
    git: &Git,
    vault: &Path,
    branch: &str,
    upstream: &str,
) -> Result<Option<String>, GitError> {
    let remote_prefix = format!("refs/remotes/{REMOTE}/app/");
    let refs = lines(&git.run(
        vault,
        &[
            "for-each-ref",
            "--format=%(refname)",
            &remote_prefix,
            "refs/heads/app/",
        ],
    )?);
    let mut on_branch = Vec::new();
    for r in refs {
        if answers(git, vault, &["merge-base", "--is-ancestor", &r, branch])?
            && !answers(git, vault, &["merge-base", "--is-ancestor", &r, upstream])?
        {
            on_branch.push(r);
        }
    }
    let mut landed = Vec::new();
    for r in &on_branch {
        if landed_in(git, vault, r, upstream)? {
            landed.push((count(git, vault, r)?, r.clone()));
        }
    }
    landed.sort_by_key(|a| std::cmp::Reverse(a.0));
    let Some((_, newest)) = landed.first().cloned() else {
        return Ok(None);
    };
    for r in &on_branch {
        if landed.iter().any(|(_, l)| l == r) {
            continue;
        }
        if !answers(git, vault, &["merge-base", "--is-ancestor", r, &newest])? {
            return Ok(None);
        }
    }
    Ok(Some(newest))
}

/// git 이 스스로 푼 병합인가 — 두 부모를 다시 합친 결과가 그 커밋과 같다(사람이 고른 것이 없다)
fn clean_merge(git: &Git, vault: &Path, merge: &str) -> Result<bool, GitError> {
    let out = git.run(vault, &["rev-list", "--parents", "-n", "1", merge])?;
    let parents: Vec<&str> = out.split_whitespace().skip(1).collect();
    if parents.len() != 2 {
        return Ok(false);
    }
    let tree = match git.run(
        vault,
        &["merge-tree", "--write-tree", parents[0], parents[1]],
    ) {
        Ok(out) => out,
        // exit 1 = 충돌 — 사람이 골랐다
        Err(GitError::Failed { .. }) => return Ok(false),
        Err(err) => return Err(err),
    };
    let own = git.run(vault, &["rev-parse", &format!("{merge}^{{tree}}")])?;
    Ok(tree.lines().next().map(str::trim) == Some(own.trim()))
}

/// 팀에 들어간 요청 뒤에 쌓인 내 커밋만 팀 최신 위로 다시 얹는다 — 걸리면 원래대로 돌려 두고 false
fn replay_past_landed(
    git: &Git,
    vault: &Path,
    branch: &str,
    upstream: &str,
) -> Result<bool, GitError> {
    let Some(landed) = landed_request(git, vault, branch, upstream)? else {
        return Ok(false);
    };
    if !tracked_clean(git, vault)? {
        return Ok(false);
    }
    let not_landed = format!("^{landed}");
    let not_upstream = format!("^{upstream}");
    let mine = lines(&git.run(
        vault,
        &[
            "rev-list",
            "--reverse",
            "--no-merges",
            branch,
            &not_landed,
            &not_upstream,
        ],
    )?);
    let merges = lines(&git.run(
        vault,
        &["rev-list", "--merges", branch, &not_landed, &not_upstream],
    )?);
    for merge in &merges {
        if !clean_merge(git, vault, merge)? {
            return Ok(false);
        }
    }
    let before = git.run(vault, &["rev-parse", "HEAD"])?.trim().to_string();
    if !tracked_clean(git, vault)? {
        return Ok(false);
    }
    let identity = git.identity();
    let replay = || -> Result<(), GitError> {
        git.run(vault, &["reset", "-q", "--hard", upstream])?;
        if !mine.is_empty() {
            let mut args = with_identity(&identity, &["cherry-pick", "--empty=drop"]);
            args.extend(mine.iter().map(String::as_str));
            git.run(vault, &args)?;
        }
        Ok(())
    };
    match replay() {
        Ok(()) => Ok(true),
        Err(err) => {
            eprintln!("[doki] could not replay commits after the merged request: {err}");
            let _ = git.run(vault, &["cherry-pick", "--abort"]);
            git.run(vault, &["reset", "-q", "--hard", &before])?;
            Ok(false)
        }
    }
}

/// 아직 팀에 안 들어간 작업 브랜치에 남는다 — 동료가 같은 브랜치에 올린 것과 팀 최신을 합친다(되감지 않는다)
fn receive_on_held(git: &Git, vault: &Path, held: &str, sources: &[String]) -> Step<Received> {
    let mut received = 0;
    for source in sources {
        let incoming = count(git, vault, &format!("HEAD..{source}"))?;
        if incoming == 0 {
            continue;
        }
        received += incoming;
        let conflicts = merge_from(git, vault, source)?;
        if !conflicts.is_empty() {
            return Ok(done(
                received,
                conflicts,
                Some(held.into()),
                None,
                Some(Via::Merge),
            ));
        }
    }
    let via = (received > 0).then_some(Via::Merge);
    Ok(done(received, vec![], Some(held.into()), None, via))
}

enum Home {
    Arrived,
    SwitchBlocked,
    CarryFailed,
}

/// 어제 브랜치에서 기본 줄기로 돌아가며 앱이 그 브랜치에 남긴 커밋(`carry`)을 챙겨 온다.
/// 챙기지 못하면 원래 브랜치로 돌아가 CarryFailed — 앱 커밋을 숨은 브랜치에 두고 떠나지 않는다
fn return_home(
    git: &Git,
    vault: &Path,
    held: &str,
    default_branch: &str,
    upstream: &str,
    carry: &[String],
) -> Result<Home, GitError> {
    match git.run(vault, &["switch", default_branch]) {
        Ok(_) => {}
        Err(GitError::Failed { stderr, .. })
            if stderr
                .to_lowercase()
                .contains("untracked working tree files would be overwritten") =>
        {
            return Ok(Home::SwitchBlocked);
        }
        Err(err) => return Err(err),
    }
    if carry.is_empty() {
        return Ok(Home::Arrived);
    }
    if upstream != default_branch
        && count(git, vault, &format!("{upstream}..{default_branch}"))? == 0
    {
        git.run(vault, &["merge", "--ff-only", "-q", upstream])?;
    }
    let identity = git.identity();
    let mut args = with_identity(&identity, &["cherry-pick", "--empty=drop"]);
    args.extend(carry.iter().map(String::as_str));
    match git.run(vault, &args) {
        Ok(_) => Ok(Home::Arrived),
        Err(err) => {
            eprintln!("[doki] could not carry app commits onto the default branch: {err}");
            let _ = git.run(vault, &["cherry-pick", "--abort"]);
            git.run(vault, &["checkout", "-q", held])?;
            Ok(Home::CarryFailed)
        }
    }
}

/// 지금 브랜치 이름 — git 기록이 없는 보관함이면 None
fn current_branch(git: &Git, vault: &Path) -> Option<String> {
    match git.run(vault, &["branch", "--show-current"]) {
        Ok(out) => Some(out.trim().to_string()),
        Err(err) => {
            if vault.join(".git").exists() {
                eprintln!("[doki] could not read the current branch: {err}");
            }
            None
        }
    }
}

/// 받기 옵션 — `signed_in` 은 앱 GitHub 로그인이 있나, `fetch_timeout` 은 가져오기 상한(없으면 10분)
#[derive(Debug, Clone, Copy, Default)]
pub struct ReceiveOpts {
    pub signed_in: bool,
    pub fetch_timeout: Option<Duration>,
}

/// 팀 변경을 받는다. 받을 것이 없거나 연결이 없으면 조용히 0건이다.
/// 어제의 작업 브랜치에 남아 있으면 스스로 푼다. 저장 안 한 편집은 먼저 `save:` 로 남긴다.
/// 충돌이 나면 고르기를 기다리는 상태 그대로 두고 파일 목록을 돌려준다(해소는 `resolve_conflict`).
/// `busy` = 위키화·확정이 보관함을 쓰는 중인가(앱이 쥔 잠금) — 잠금 파일은 여기서 본다
pub fn receive(
    git: &Git,
    vault: &Path,
    opts: ReceiveOpts,
    busy: &dyn Fn() -> bool,
) -> Result<Received, SyncFailure> {
    match receive_inner(git, vault, opts, busy) {
        Ok(received) => Ok(received),
        Err(Stop::Failure(failure)) => Err(failure),
        Err(Stop::Git(err)) => {
            eprintln!("[doki] team receive failed: {err}");
            Err(SyncFailure::Failed {
                detail: err.to_string(),
            })
        }
    }
}

fn receive_inner(
    git: &Git,
    vault: &Path,
    opts: ReceiveOpts,
    busy: &dyn Fn() -> bool,
) -> Step<Received> {
    let locked = || busy() || locked_by_ingest(vault);
    let current = current_branch(git, vault);
    let default_branch = match &current {
        None => None,
        Some(_) => default_branch_of(git, vault)?,
    };
    let held = match &current {
        Some(c) if !c.is_empty() && Some(c.as_str()) != default_branch => Some(c.clone()),
        _ => None,
    };
    let Some(remote) = read_remote(git, vault) else {
        return Ok(done(0, vec![], held, Some(SyncSkip::NoRemote), None));
    };
    // 고르기를 기다리는 충돌이 남아 있으면 그것부터 — 자동 저장도 하지 않는다(충돌 표식을 커밋하면 안 된다)
    let pending = pending_conflicts(git, vault);
    if !pending.is_empty() {
        return Ok(done(0, pending, held, None, None));
    }
    // 받으러 나가 로그인 실패를 읽는 대신 다시 연결하라고 먼저 말한다
    if is_github_https(&remote.url) && !opts.signed_in {
        return Ok(done(0, vec![], held, Some(SyncSkip::SignedOut), None));
    }
    let (Some(default_branch), Some(current)) = (default_branch, current.as_deref()) else {
        return Ok(done(0, vec![], held, Some(SyncSkip::Stuck), None));
    };
    if current.is_empty() || mid_operation(git, vault)? {
        return Ok(done(0, vec![], held, Some(SyncSkip::Stuck), None));
    }
    // 승인 대기 중인 위키화는 사람이 확정할 때까지 그대로 둔다
    if is_work_branch(current) {
        return Ok(done(0, vec![], held, Some(SyncSkip::ReviewPending), None));
    }
    if locked() {
        return Ok(done(0, vec![], held, Some(SyncSkip::Busy), None));
    }

    // 네트워크를 먼저 끝낸다 — 자동 저장부터 병합·되감기까지는 기다림 없이 한 번에 돈다
    let spawn_opts = SpawnOpts {
        timeout: opts.fetch_timeout.unwrap_or(doki_git::GIT_TIMEOUT),
        ..SpawnOpts::default()
    };
    let fetched = git.spawn(vault, &["fetch", REMOTE, default_branch], &spawn_opts);
    if let Err(run) = &fetched {
        // 팀 저장소가 아직 비어 있다(만들고 첫 올리기 전) — 받을 것이 없는 것이지 실패가 아니다
        if run.failure == FailureCause::Exit
            && NO_REMOTE_REF.is_match(&run.stderr)
            && remote_is_empty(git, vault)
        {
            return Ok(done(0, vec![], held, None, None));
        }
        return Err(Stop::Failure(fetch_failed(run)));
    }
    let own_fetched = match &held {
        None => false,
        Some(h) => match git.spawn(vault, &["fetch", REMOTE, h], &spawn_opts) {
            Ok(_) => true,
            // 원격에 그 브랜치가 없으면(올린 적 없음·머지 뒤 지움) 팀 최신만 합친다. 연결 실패는 알린다
            Err(run) if NO_REMOTE_REF.is_match(&run.stderr) => false,
            Err(run) => return Err(Stop::Failure(fetch_failed(&run))),
        },
    };
    // 기다리는 동안 위키화·확정이 시작됐을 수 있다
    if locked() {
        return Ok(done(0, vec![], held, Some(SyncSkip::Busy), None));
    }

    let upstream = format!("{REMOTE}/{default_branch}");
    let Some(held) = held else {
        // 받을 것이 없으면 자동 저장도 하지 않는다 — 앱 밖에서 하던 작업을 말없이 커밋해 보낼 목록에 섞지 않게
        if count(git, vault, &format!("{default_branch}..{upstream}"))? == 0 {
            return Ok(done(0, vec![], None, None, None));
        }
        doki_ingest::prepare::save_edits(git, vault)?;
        return receive_on_default(git, vault, default_branch);
    };
    doki_ingest::prepare::save_edits(git, vault)?;
    let sources: Vec<String> = if own_fetched {
        vec![format!("{REMOTE}/{held}"), upstream.clone()]
    } else {
        vec![upstream.clone()]
    };
    let (carry, foreign) = stranded_commits(git, vault, &held, &upstream)?;
    if !foreign_landed(git, vault, &foreign, &upstream)? {
        return receive_on_held(git, vault, &held, &sources);
    }
    // 돌아가며 기본 줄기를 팀 최신으로 당기면 그만큼이 받은 것이다
    let behind = count(git, vault, &format!("{default_branch}..{upstream}"))?;
    let moved = match return_home(git, vault, &held, default_branch, &upstream, &carry) {
        Ok(moved) => moved,
        Err(err) => {
            eprintln!("[doki] switch to the default branch failed: {err}");
            return Err(Stop::Failure(SyncFailure::SwitchFailed));
        }
    };
    match moved {
        Home::SwitchBlocked => Ok(done(
            0,
            vec![],
            Some(held),
            Some(SyncSkip::SwitchBlocked),
            None,
        )),
        Home::CarryFailed => receive_on_held(git, vault, &held, &sources),
        Home::Arrived => {
            let mut home = receive_on_default(git, vault, default_branch)?;
            home.received = home.received.max(behind);
            Ok(home)
        }
    }
}

/// 원격에 줄기가 하나도 없다 — 읽지 못했으면 비었다고 하지 않는다
fn remote_is_empty(git: &Git, vault: &Path) -> bool {
    git.spawn(
        vault,
        &["ls-remote", "--heads", REMOTE],
        &SpawnOpts::default(),
    )
    .is_ok_and(|run| run.stdout.trim().is_empty())
}

/// 팀에 새로 올라온 것이 있는지 가져와 두기만 한다 — 합치지 않는다. 연결이 없거나 가져오지 못하면 조용히 넘어간다
pub fn look_for_team_changes(git: &Git, vault: &Path) {
    let Ok(Some(branch)) = default_branch_of(git, vault) else {
        return;
    };
    if read_remote(git, vault).is_none() {
        return;
    }
    let opts = SpawnOpts {
        timeout: Duration::from_secs(60),
        ..SpawnOpts::default()
    };
    if let Err(run) = git.spawn(vault, &["fetch", REMOTE, branch], &opts)
        && run.failure != FailureCause::Login
    {
        eprintln!("[doki] team change check failed: {}", run.stderr.trim());
    }
}

fn default_and_remote(git: &Git, vault: &Path) -> Option<&'static str> {
    read_remote(git, vault)?;
    default_branch_of(git, vault).ok().flatten()
}

fn count_or_zero(git: &Git, vault: &Path, range: &str) -> u32 {
    count(git, vault, range).unwrap_or(0)
}

/// 아직 팀에 올리지 않은 내 작업 수 — 연결이 없거나 한 번도 올린 적 없으면 0
pub fn unpushed_count(git: &Git, vault: &Path) -> u32 {
    default_and_remote(git, vault).map_or(0, |b| {
        count_or_zero(git, vault, &format!("{REMOTE}/{b}..{b}"))
    })
}

/// 팀에 올라왔는데 아직 안 받은 변경 수 — 마지막으로 가져온 것 기준(네트워크 없음). HEAD 기준이다
pub fn unreceived_count(git: &Git, vault: &Path) -> u32 {
    default_and_remote(git, vault).map_or(0, |b| {
        count_or_zero(git, vault, &format!("HEAD..{REMOTE}/{b}"))
    })
}

/// 안 올린 작업이 바꾼 파일 — 올리기 전에 이름을 보여 준다
pub fn unpushed_files(git: &Git, vault: &Path) -> Vec<String> {
    let Some(b) = default_and_remote(git, vault) else {
        return Vec::new();
    };
    let range = format!("{REMOTE}/{b}...{b}");
    git.run(vault, &["diff", "-z", "--name-only", &range])
        .map(|out| zero_split(&out))
        .unwrap_or_default()
}

/// 앱 밖에서 새로 만들어 git 이 아직 모르는 문서 — `.gitignore` 가 막는 것과 문서가 아닌 것은 뺀다
pub fn new_docs(git: &Git, vault: &Path) -> Vec<String> {
    if read_remote(git, vault).is_none() {
        return Vec::new();
    }
    let mut docs: Vec<String> = git
        .run(vault, &["ls-files", "-z", "--others", "--exclude-standard"])
        .map(|out| zero_split(&out))
        .unwrap_or_default()
        .into_iter()
        .filter(|rel| doki_wiki::is_vault_doc(rel))
        .collect();
    docs.sort();
    docs
}

/// 사람이 고른 새 문서를 앱 커밋으로 저장한다 — 지금도 새 문서 목록에 있는 것만. 막히면 그 사유
pub fn commit_new_docs(
    git: &Git,
    vault: &Path,
    picked: &[String],
) -> Result<Option<CommitBlocked>, GitError> {
    let known = new_docs(git, vault);
    let paths: Vec<&str> = picked
        .iter()
        .filter(|p| known.contains(p))
        .map(String::as_str)
        .collect();
    if paths.is_empty() {
        return Ok(None);
    }
    if let Some(blocked) = commit_blocked(git, vault)? {
        return Ok(Some(blocked));
    }
    // ui-hangul-ignore: 볼트 커밋 제목(D8)
    let subject = if paths.len() == 1 {
        format!("edit: {}", paths[0])
    } else {
        format!("edit: {} 외 {}개", paths[0], paths.len() - 1)
    };
    let mut add = vec!["--literal-pathspecs", "add", "--"];
    add.extend(&paths);
    git.run(vault, &add)?;
    let identity = git.identity();
    let mut commit = with_identity(&identity, &[]);
    commit.insert(0, "--literal-pathspecs");
    commit.extend(["commit", "-q", "-m", subject.as_str(), "--"]);
    commit.extend(&paths);
    git.run(vault, &commit)?;
    Ok(None)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum ConflictPick {
    Team,
    Mine,
}

/// 나란히 보여 줄 두 내용 — 한쪽이 지웠으면 그쪽은 None
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
pub struct ConflictSides {
    pub path: String,
    pub team: Option<String>,
    pub mine: Option<String>,
}

/// 고를 수 없는 이유
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum ConflictFailure {
    PickUnavailable,
    BothUnreadable,
}

/// 고르기를 기다리는 파일의 한쪽 — `:2:` 내 것, `:3:` 팀 것. 한쪽이 지운 충돌엔 그 스테이지가 없다(None)
fn side_content(
    git: &Git,
    vault: &Path,
    path: &str,
    stage: u8,
) -> Result<Option<String>, GitError> {
    let staged = lines(&git.run(vault, &["ls-files", "-u", "--", path])?)
        .iter()
        .any(|line| {
            line.split('\t')
                .next()
                .is_some_and(|meta| meta.trim().ends_with(&format!(" {stage}")))
        });
    if !staged {
        return Ok(None);
    }
    git.run(vault, &["show", &format!(":{stage}:{path}")])
        .map(Some)
}

pub fn conflict_sides(
    git: &Git,
    vault: &Path,
    path: &str,
) -> Result<ConflictSides, ConflictFailure> {
    if !pending_conflicts(git, vault).iter().any(|p| p == path) {
        return Err(ConflictFailure::PickUnavailable);
    }
    let read = || -> Result<ConflictSides, GitError> {
        Ok(ConflictSides {
            path: path.into(),
            team: side_content(git, vault, path, 3)?,
            mine: side_content(git, vault, path, 2)?,
        })
    };
    read().map_err(|err| {
        eprintln!("[doki] could not read both sides of {path}: {err}");
        ConflictFailure::BothUnreadable
    })
}

/// 고르지 않은 쪽을 남겨 둘 이름 — `wiki/INDEX.md` + 팀 고름 → `wiki/INDEX-충돌-내것-2026-09-16.md`. 날짜는 이 컴퓨터의 날짜
pub fn kept_aside_name(path: &str, pick: ConflictPick, taken: &dyn Fn(&str) -> bool) -> String {
    let date = jiff::Zoned::now().strftime("%Y-%m-%d").to_string();
    // ui-hangul-ignore: 충돌 파일 이름 — 디스크에 남는 이름(D8)
    let side = match pick {
        ConflictPick::Team => "내것",
        ConflictPick::Mine => "팀것",
    };
    let slash = path.rfind('/').map_or(0, |i| i + 1);
    let (stem, ext) = match path[slash..].rfind('.') {
        Some(dot) if dot > 0 => path.split_at(slash + dot),
        _ => (path, ""),
    };
    // ui-hangul-ignore: 충돌 파일 이름(D8)
    let base = format!("{stem}-충돌-{side}-{date}");
    let first = format!("{base}{ext}");
    if !taken(&first) {
        return first;
    }
    (2u32..)
        .map(|n| format!("{base}-{n}{ext}"))
        .find(|name| !taken(name))
        .unwrap_or(first)
}

/// 한 파일의 고르기를 끝낸다 — 고르지 않은 쪽은 버리지 않고 옆에 남긴다. 남은 것이 없으면 받기를 마무리한다
pub fn resolve_conflict(
    git: &Git,
    vault: &Path,
    path: &str,
    pick: ConflictPick,
) -> Result<Vec<String>, ConflictFailure> {
    if !pending_conflicts(git, vault).iter().any(|p| p == path) {
        return Err(ConflictFailure::PickUnavailable);
    }
    let sides = || -> Result<(Option<String>, Option<String>), GitError> {
        Ok((
            side_content(git, vault, path, 2)?,
            side_content(git, vault, path, 3)?,
        ))
    };
    let (mine, theirs) = sides().map_err(|err| {
        eprintln!("[doki] could not read conflict sides of {path}: {err}");
        ConflictFailure::BothUnreadable
    })?;
    let (chosen, other) = match pick {
        ConflictPick::Team => (theirs, mine),
        ConflictPick::Mine => (mine, theirs),
    };
    let finish = || -> Result<Vec<String>, String> {
        let full = vault.join(path);
        match &chosen {
            None => {
                let _ = fs::remove_file(&full);
            }
            Some(text) => fs::write(&full, text).map_err(|e| e.to_string())?,
        }
        let aside = other.as_ref().map(|text| {
            let name = kept_aside_name(path, pick, &|n| vault.join(n).exists());
            (name, text)
        });
        if let Some((name, text)) = &aside {
            fs::write(vault.join(name), text).map_err(|e| e.to_string())?;
        }
        let mut add = vec!["--literal-pathspecs", "add", "-A", "--", path];
        if let Some((name, _)) = &aside {
            add.push(name);
        }
        git.run(vault, &add).map_err(|e| e.to_string())?;
        let remaining = pending_conflicts(git, vault);
        if remaining.is_empty() {
            let identity = git.identity();
            git.run(vault, &with_identity(&identity, &["commit", "--no-edit"]))
                .map_err(|e| e.to_string())?;
        }
        Ok(remaining)
    };
    finish().map_err(|err| {
        eprintln!("[doki] could not finish the pick for {path}: {err}");
        ConflictFailure::BothUnreadable
    })
}

/// 화면 상태 — 마지막 받기 결과 + 매번 세는 수(Electron 판 `SyncState` 와 같은 모양, `error` 는 종류)
#[derive(Debug, Clone, PartialEq, Default, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncState {
    pub received: u32,
    pub conflicts: Vec<String>,
    /// 마지막으로 받은 시각(ms)
    pub at: Option<f64>,
    pub error: Option<SyncFailure>,
    pub running: bool,
    pub ahead: u32,
    pub ahead_files: Vec<String>,
    pub new_docs: Vec<String>,
    pub behind: u32,
    pub shared: Option<SharedReview>,
    pub skipped: Option<SyncSkip>,
    pub held: Option<String>,
    pub via: Option<Via>,
}

/// 보관함에서 매번 세는 수
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Counts {
    pub ahead: u32,
    pub ahead_files: Vec<String>,
    pub new_docs: Vec<String>,
    pub behind: u32,
    pub shared: Option<SharedReview>,
}

pub fn counts(git: &Git, vault: &Path) -> Counts {
    let ahead = unpushed_count(git, vault);
    Counts {
        ahead,
        ahead_files: unpushed_files(git, vault),
        new_docs: new_docs(git, vault),
        behind: unreceived_count(git, vault),
        shared: crate::share::edit_share_state(git, vault, ahead),
    }
}

impl SyncState {
    pub fn with_counts(mut self, counts: Counts, has_remote: bool) -> Self {
        self.ahead = counts.ahead;
        self.ahead_files = counts.ahead_files;
        self.new_docs = counts.new_docs;
        self.behind = counts.behind;
        self.shared = counts.shared;
        // 앱 밖에서 연결을 붙였으면 마지막 받기의 "연결 안 됨" 이 낡는다
        if self.skipped == Some(SyncSkip::NoRemote) && has_remote {
            self.skipped = None;
        }
        self
    }

    /// 승인을 끝내 작업 브랜치를 떠났으면 마지막 받기의 "승인 대기 중" 이 낡는다 — 다음 받기까지 남아 있던 줄을 지운다.
    /// 머물던 곳이 작업 브랜치였으면 그 이름도 낡는다 — 팀 저장소가 없으면 받기가 안 돌아
    /// "지난번 작업에 머물러 있어요" 가 기본 줄기로 돌아온 뒤에도 남았다(2026-12-02 실기)
    pub fn with_branch(mut self, on_work_branch: bool) -> Self {
        if on_work_branch {
            return self;
        }
        // 승인 대기의 held 는 늘 작업 브랜치다(받기가 작업 브랜치에서만 ReviewPending 을 낸다)
        if self.held.as_deref().is_some_and(is_work_branch) {
            self.held = None;
        }
        if self.skipped == Some(SyncSkip::ReviewPending) {
            self.skipped = None;
        }
        self
    }

    /// 받기 결과를 얹는다
    pub fn with_received(mut self, outcome: Result<Received, SyncFailure>, now_ms: f64) -> Self {
        self.running = false;
        match outcome {
            Ok(r) => {
                self.received = r.received;
                self.conflicts = r.conflicts;
                self.skipped = r.skipped;
                self.held = r.held;
                self.via = r.via;
                self.error = None;
                self.at = Some(now_ms);
            }
            Err(failure) => {
                self.error = Some(failure);
            }
        }
        self
    }

    /// 올리기 직전 받기 결과가 올리기를 막는가
    pub fn push_blocked(&self) -> Option<crate::PushFailure> {
        if let Some(error) = &self.error {
            return Some(crate::PushFailure::Sync {
                reason: error.clone(),
            });
        }
        if !self.conflicts.is_empty() {
            return Some(crate::PushFailure::Conflict);
        }
        if matches!(
            self.skipped,
            Some(SyncSkip::Stuck | SyncSkip::SwitchBlocked)
        ) {
            return Some(crate::PushFailure::Stuck);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaving_the_work_branch_clears_a_stale_review_pending() {
        let waiting = SyncState {
            skipped: Some(SyncSkip::ReviewPending),
            held: Some("app/ingest-2026-12-02".into()),
            ..SyncState::default()
        };
        assert_eq!(waiting.clone().with_branch(true), waiting);
        let after = waiting.with_branch(false);
        assert_eq!(after.skipped, None);
        assert_eq!(after.held, None);
        let busy = SyncState {
            skipped: Some(SyncSkip::Busy),
            ..SyncState::default()
        };
        assert_eq!(busy.clone().with_branch(false), busy);
        // 팀 저장소 없이 작업 브랜치에 머물렀다가 승인으로 돌아오면 머문 곳만 지우고 "연결 안 됨" 은 남긴다
        let no_remote = SyncState {
            skipped: Some(SyncSkip::NoRemote),
            held: Some("app/ingest-2026-12-02".into()),
            ..SyncState::default()
        };
        assert_eq!(no_remote.clone().with_branch(true), no_remote);
        let home = no_remote.with_branch(false);
        assert_eq!(home.skipped, Some(SyncSkip::NoRemote));
        assert_eq!(home.held, None);
        // 사람이 만든 다른 줄기에 머문 것은 낡지 않는다
        let own = SyncState {
            skipped: Some(SyncSkip::NoRemote),
            held: Some("drafts".into()),
            ..SyncState::default()
        };
        assert_eq!(own.clone().with_branch(false), own);
    }
}
