//! 노트 실행 하나의 앞뒤(Electron 판 `note-run.ts`) — 판정은 디스크가 정한다. 엔진의 file-change 는 "누가 썼나" 를 가리는
//! 보조 근거이자 보관함 밖 쓰기를 알리는 인계철선이다. 여기 함수는 보관함 git 잠금·활동 칸을 이미 잡은 채로 부른다(`NoteDesk`).
//! ui-hangul-ignore: 개발자 주석·볼트에 남는 커밋 문구

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::UNIX_EPOCH;

use doki_engine::oneshot::ingest_lock;
use doki_git::{Git, GitError};
use doki_ingest::prepare::save_edits;
use doki_vault::{default_branch_of, is_work_branch};

use crate::line_diff::{line_hunks, revert_hunk};
use crate::pure::{is_dir_entry, is_ignore_file, parse_status, sha256, slug_of, untracked_code};
use crate::scope::{allowed_for_note, ignored_by_git, vault_rel_of};
use crate::store::{Before, RunRecord, RunState, RunStore, Sig};
use crate::types::{
    Blocked, ChangeFile, ChangeHunk, ChangeKind, ChangeSet, ChangeState, HunkRejectOutcome,
    HunkReview, NoteRefusal, NoteUndoOutcome, ReadonlyReason, push_once,
};

const KEEP_RUNS: usize = 200;
const KEEP_MS: i64 = 30 * 24 * 60 * 60 * 1000;
/// 사본 없는 비추적 파일의 해시 상한 — 큰 자료는 크기·수정 시각으로만 본다
const HASH_LIMIT: u64 = 1024 * 1024;
/// 실행 전에 해시하는 파일 수 상한 — 커밋 전 자료가 많아도 준비가 오래 멈추지 않게
const HASH_COUNT: usize = 500;
/// 쓴 파일을 file-change 로 알리는 도구와 읽기만 하는 도구. 그 밖의 도구(claude Bash·codex 명령)는 셸로 본다
const KNOWN_TOOLS: [&str; 8] = [
    "Read",
    "Glob",
    "Grep",
    "Write",
    "Edit",
    "MultiEdit",
    "WebSearch",
    "WebFetch",
];

const STATUS: [&str; 5] = ["status", "--porcelain=v1", "-z", "--no-renames", "-uall"];
// 노트 범위의 무시 파일(`private/` 가 보통 무시된다)까지 본다. 보관함 전체의 무시 파일은 너무 많다
const NOTE_PATHSPECS: [&str; 4] = [
    ":(literal)private",
    ":(literal)outputs",
    ":(literal)areas",
    ":(glob)projects/*/outputs/**",
];
// 무시 규칙 파일 자신 — `*` 한 줄짜리 새 `.gitignore` 는 자기 자신까지 가린다
const IGNORE_PATHSPECS: [&str; 1] = [":(glob)**/.gitignore"];

type Fallible<T> = Result<T, String>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn sig_of(full: &Path) -> Option<Sig> {
    let meta = fs::symlink_metadata(full).ok()?;
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0);
    Some(Sig {
        size: meta.len(),
        mtime_ms,
    })
}

fn read_or_none(full: &Path) -> Option<Vec<u8>> {
    fs::read(full).ok()
}

fn is_file(full: &Path) -> bool {
    fs::symlink_metadata(full).is_ok_and(|m| m.is_file())
}

fn copy_into(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(from, to).map(|_| ())
}

fn remove_file(full: &Path) {
    if let Err(err) = fs::remove_file(full)
        && err.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("[doki] could not remove {}: {err}", full.display());
    }
}

fn vault_status(git: &Git, vault: &Path) -> Result<BTreeMap<String, String>, GitError> {
    let mut all = parse_status(&git.run(vault, &STATUS)?);
    for pathspecs in [&NOTE_PATHSPECS[..], &IGNORE_PATHSPECS[..]] {
        let mut args: Vec<&str> = STATUS.to_vec();
        args.extend(["--ignored=traditional", "--"]);
        args.extend(pathspecs);
        for (rel, code) in parse_status(&git.run(vault, &args)?) {
            if code == "!!" {
                all.insert(rel, code);
            }
        }
    }
    Ok(all)
}

/// 경로 지정 커밋 — 파일명의 `*`·`[` 를 패턴으로 읽지 않는다. 바뀐 게 없으면 커밋하지 않는다
pub(crate) fn commit_paths(
    git: &Git,
    vault: &Path,
    paths: &[String],
    subject: &str,
) -> Result<(), GitError> {
    if paths.is_empty() {
        return Ok(());
    }
    let with = |head: &[&str]| -> Vec<String> {
        head.iter()
            .map(|s| (*s).to_string())
            .chain(paths.iter().cloned())
            .collect()
    };
    let run = |args: Vec<String>| {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        git.run(vault, &refs)
    };
    run(with(&["--literal-pathspecs", "add", "--"]))?;
    let staged = run(with(&[
        "--literal-pathspecs",
        "diff",
        "--cached",
        "--name-only",
        "-z",
        "--",
    ]))?;
    if staged.is_empty() {
        return Ok(());
    }
    let mut commit: Vec<String> = vec!["--literal-pathspecs".into()];
    commit.extend(git.identity());
    commit.extend(["commit", "-q", "-m", subject, "--"].map(String::from));
    commit.extend(paths.iter().cloned());
    run(commit).map(|_| ())
}

fn current_branch(git: &Git, vault: &Path) -> Result<String, GitError> {
    Ok(git
        .run(vault, &["branch", "--show-current"])?
        .trim()
        .to_string())
}

/// 병합·되감기·골라 넣기가 멈춰 있다
fn mid_operation(git: &Git, vault: &Path) -> Result<bool, GitError> {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum How {
    Created,
    Edited,
    Deleted,
}

#[derive(Debug, Clone)]
struct Changed {
    rel: String,
    how: How,
    tracked: bool,
    dir: bool,
}

enum Restore {
    Restored,
    Left,
    Failed,
}

pub(crate) struct Shared {
    pub(crate) store: RunStore,
    now: Box<dyn Fn() -> i64 + Send + Sync>,
    /// 이 프로세스에서 아직 도는 실행 — 복구가 건드리지 않는다
    live: Mutex<HashSet<String>>,
}

/// 되돌릴 고친 곳 하나 — 어느 카드의 어느 파일, 검토 때 본 순번과 내용 해시
#[derive(Debug, Clone, Copy)]
pub struct HunkPick<'a> {
    pub change_id: &'a str,
    pub conversation: &'a str,
    pub rel: &'a str,
    pub index: usize,
    pub hash: &'a str,
}

/// 노트 실행 기록 — 앱에 하나
#[derive(Clone)]
pub struct NoteRuns {
    pub(crate) shared: Arc<Shared>,
}

/// 도는 노트 실행 하나 — 엔진이 알린 것을 쌓고, 끝에 `finish` 로 판정한다
pub struct NoteRun {
    shared: Arc<Shared>,
    vault: PathBuf,
    record: RunRecord,
}

impl NoteRuns {
    /// `root` = 스냅샷 루트(`<앱 데이터>/snapshots`)
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self::with_clock(root, || jiff::Timestamp::now().as_millisecond())
    }

    pub fn with_clock(
        root: impl Into<PathBuf>,
        now: impl Fn() -> i64 + Send + Sync + 'static,
    ) -> Self {
        Self {
            shared: Arc::new(Shared {
                store: RunStore::new(root),
                now: Box::new(now),
                live: Mutex::new(HashSet::new()),
            }),
        }
    }

    pub fn store(&self) -> &RunStore {
        &self.shared.store
    }

    /// 되돌릴 기록이 아직 있나
    pub fn has(&self, vault: &Path, change_id: &str) -> bool {
        self.shared.store.read_record(vault, change_id).is_some()
    }

    /// 노트를 쓸 수 없는 상태면 그 이유
    fn readonly_reason(git: &Git, vault: &Path) -> Result<Option<ReadonlyReason>, GitError> {
        if !vault.join(".git").exists() {
            return Ok(Some(ReadonlyReason::NoGit));
        }
        if ingest_lock(vault).exists() {
            return Ok(Some(ReadonlyReason::WikiBusy));
        }
        let current = current_branch(git, vault)?;
        if current.is_empty()
            || default_branch_of(git, vault)?.is_none()
            || mid_operation(git, vault)?
        {
            return Ok(Some(ReadonlyReason::Stuck));
        }
        Ok(None)
    }

    /// 30일 또는 200회 중 먼저 닿는 쪽 — 오래된 것부터 지운다. 도는 실행은 건드리지 않는다
    fn prune(&self, vault: &Path) {
        let (list, failed) = self.shared.store.read_all(vault);
        // 못 읽은 기록이 하나라도 있으면 이 목록이 전부라고 말할 수 없다 — 정책 밖 삭제를 막는다
        if failed > 0 {
            eprintln!("[doki] unreadable note run records exist; not pruning old records");
            return;
        }
        let mut done: Vec<RunRecord> = list
            .into_iter()
            .filter(|r| r.state == RunState::Done)
            .collect();
        done.sort_by_key(|a| std::cmp::Reverse(a.started_at));
        let now = (self.shared.now)();
        for (index, record) in done.iter().enumerate() {
            if index >= KEEP_RUNS || now - record.started_at > KEEP_MS {
                let _ = fs::remove_dir_all(self.shared.store.run_dir(vault, &record.id));
            }
        }
    }

    /// 실행을 시작한다 — 실행 전 상태를 적어 둔다. 노트를 쓸 수 없으면 그 이유
    pub fn begin(
        &self,
        git: &Git,
        vault: &Path,
        conversation: &str,
    ) -> Result<NoteRun, ReadonlyReason> {
        match Self::readonly_reason(git, vault) {
            Ok(Some(reason)) => return Err(reason),
            Ok(None) => {}
            Err(err) => {
                eprintln!("[doki] note run prepare failed: {err}");
                return Err(ReadonlyReason::ReadFailed);
            }
        }
        let current = current_branch(git, vault).map_err(|_| ReadonlyReason::ReadFailed)?;
        let ignored_only = is_work_branch(&current);
        // 승인 대기 중에는 저장하지 않는다 — 저장 커밋이 승인 목록에 섞인다
        if !ignored_only && let Err(err) = save_edits(git, vault) {
            eprintln!("[doki] autosave before note run failed: {err:?}");
            return Err(ReadonlyReason::SaveFailed);
        }
        self.prune(vault);
        let base = git
            .run(vault, &["rev-parse", "HEAD"])
            .map_err(|_| ReadonlyReason::ReadFailed)?
            .trim()
            .to_string();
        let mut record = RunRecord {
            id: uuid::Uuid::new_v4().to_string(),
            state: RunState::Running,
            conversation_id: conversation.to_string(),
            started_at: (self.shared.now)(),
            base,
            ignored_only,
            captured: false,
            before: BTreeMap::new(),
            snapshots: Vec::new(),
            saw: Vec::new(),
            shell: false,
            changes: None,
        };
        lock(&self.shared.live).insert(record.id.clone());
        let store = &self.shared.store;
        // 표식을 먼저 남긴다 — 사본을 뜨다 꺼져도 다음 시작에 이 실행을 찾는다(captured 없이)
        let recorded = store
            .write_record(vault, &record)
            .map_err(|e| e.to_string())
            .and_then(|()| self.capture(git, vault, &mut record))
            .and_then(|()| {
                record.captured = true;
                store
                    .write_record(vault, &record)
                    .map_err(|e| e.to_string())
            });
        if let Err(err) = recorded {
            eprintln!("[doki] recording state before note run failed: {err}");
            let _ = fs::remove_dir_all(store.run_dir(vault, &record.id));
            lock(&self.shared.live).remove(&record.id);
            return Err(ReadonlyReason::SaveFailed);
        }
        Ok(NoteRun {
            shared: Arc::clone(&self.shared),
            vault: vault.to_path_buf(),
            record,
        })
    }

    /// 실행 전 상태 — 자동 저장 뒤라 추적 파일은 (작업 브랜치가 아니면) 깨끗하다
    fn capture(&self, git: &Git, vault: &Path, record: &mut RunRecord) -> Fallible<()> {
        let mut hashed = 0;
        for (rel, code) in vault_status(git, vault).map_err(|e| e.to_string())? {
            let full = vault.join(&rel);
            let sig = sig_of(&full);
            let mut before = Before {
                code: code.clone(),
                sig,
                hash: None,
            };
            if let Some(sig) = sig
                && !is_dir_entry(&rel)
                && is_file(&full)
            {
                // 되돌릴 원본이 git 에 없는 것 — 비추적 노트, 작업 브랜치에서 저장 안 한 추적 파일
                let keep = !untracked_code(&code) || allowed_for_note(git, vault, &rel, false);
                if keep {
                    copy_into(
                        &full,
                        &self.shared.store.snapshot_file(vault, &record.id, &rel),
                    )
                    .map_err(|e| e.to_string())?;
                    record.snapshots.push(rel.clone());
                } else if sig.size <= HASH_LIMIT && hashed < HASH_COUNT {
                    hashed += 1;
                    before.hash = read_or_none(&full).map(|d| sha256(&d));
                }
            }
            record.before.insert(rel, before);
        }
        Ok(())
    }

    fn drop_record(&self, vault: &Path, id: &str) {
        if let Err(err) = fs::remove_dir_all(self.shared.store.run_dir(vault, id))
            && err.kind() != std::io::ErrorKind::NotFound
        {
            eprintln!("[doki] could not delete note run record {id}: {err}");
        }
    }

    fn detect(&self, git: &Git, vault: &Path, record: &RunRecord) -> Fallible<Vec<Changed>> {
        let after = vault_status(git, vault).map_err(|e| e.to_string())?;
        let store = &self.shared.store;
        let differs = |rel: &str, prev: &Before| -> bool {
            let full = vault.join(rel);
            if record.snapshots.iter().any(|s| s == rel) {
                let current = read_or_none(&full);
                let was = read_or_none(&store.snapshot_file(vault, &record.id, rel));
                return current.is_none() || was.is_none() || current != was;
            }
            if let Some(hash) = &prev.hash {
                return read_or_none(&full).is_none_or(|d| &sha256(&d) != hash);
            }
            prev.sig != sig_of(&full)
        };
        let mut changed = Vec::new();
        for (rel, code) in &after {
            let tracked = !untracked_code(code);
            let prev = record.before.get(rel);
            if is_dir_entry(rel) {
                if prev.is_none() {
                    changed.push(Changed {
                        rel: rel.clone(),
                        how: How::Created,
                        tracked,
                        dir: true,
                    });
                }
                continue;
            }
            let exists = sig_of(&vault.join(rel)).is_some();
            let edited_or_deleted = if exists { How::Edited } else { How::Deleted };
            match prev {
                None if !tracked => {
                    changed.push(Changed {
                        rel: rel.clone(),
                        how: How::Created,
                        tracked,
                        dir: false,
                    });
                }
                None => changed.push(Changed {
                    rel: rel.clone(),
                    how: edited_or_deleted,
                    tracked,
                    dir: false,
                }),
                Some(prev) if differs(rel, prev) => {
                    changed.push(Changed {
                        rel: rel.clone(),
                        how: edited_or_deleted,
                        tracked,
                        dir: false,
                    });
                }
                Some(_) => {}
            }
        }
        for (rel, prev) in &record.before {
            if after.contains_key(rel) || is_dir_entry(rel) {
                continue;
            }
            // 실행 전 더럽던 것이 깨끗해졌거나(추적) 사라졌다(비추적)
            let exists = sig_of(&vault.join(rel)).is_some();
            changed.push(Changed {
                rel: rel.clone(),
                how: if exists { How::Edited } else { How::Deleted },
                tracked: !untracked_code(&prev.code),
                dir: false,
            });
        }
        Ok(changed)
    }

    /// 범위 밖·지운 파일을 실행 전으로 — 되돌리기 전 내용은 kept/ 에 남긴다.
    /// 범위 밖 새 파일은 엔진이 썼다고 알린 것만 지운다: 실행 중 사람이 넣은 자료를 지우지 않게
    fn restore(
        &self,
        git: &Git,
        vault: &Path,
        record: &RunRecord,
        change: &Changed,
        engine_wrote: bool,
    ) -> Fallible<Restore> {
        if change.how == How::Created && !engine_wrote {
            return Ok(Restore::Left);
        }
        let store = &self.shared.store;
        let full = vault.join(&change.rel);
        if is_file(&full) {
            copy_into(
                &full,
                &store
                    .run_dir(vault, &record.id)
                    .join("kept")
                    .join(&change.rel),
            )
            .map_err(|e| e.to_string())?;
        }
        if record.snapshots.contains(&change.rel) {
            remove_file(&full);
            copy_into(&store.snapshot_file(vault, &record.id, &change.rel), &full)
                .map_err(|e| e.to_string())?;
            return Ok(Restore::Restored);
        }
        if change.how == How::Created {
            fs::remove_file(&full).map_err(|e| e.to_string())?;
            return Ok(Restore::Restored);
        }
        if change.tracked {
            git.run(
                vault,
                &[
                    "--literal-pathspecs",
                    "checkout",
                    &record.base,
                    "--",
                    &change.rel,
                ],
            )
            .map_err(|e| e.to_string())?;
            return Ok(Restore::Restored);
        }
        Ok(Restore::Failed)
    }

    fn revert(
        &self,
        git: &Git,
        vault: &Path,
        record: &RunRecord,
        change: &Changed,
        engine_wrote: bool,
        blocked: &mut Vec<Blocked>,
    ) {
        let rel = change.rel.clone();
        if change.dir {
            return push_once(blocked, Blocked::NewFolder { rel });
        }
        let result = self
            .restore(git, vault, record, change, engine_wrote)
            .unwrap_or_else(|err| {
                eprintln!(
                    "[doki] could not revert an out-of-scope change from the note run {rel}: {err}"
                );
                Restore::Failed
            });
        let line = match result {
            Restore::Left => Blocked::NewFile { rel },
            Restore::Failed => Blocked::Failed { rel },
            Restore::Restored if change.how == How::Deleted => Blocked::Restored { rel },
            Restore::Restored
                if record.ignored_only && allowed_for_note(git, vault, &rel, false) =>
            {
                Blocked::Pending { rel }
            }
            Restore::Restored => Blocked::Denied { rel },
        };
        push_once(blocked, line);
    }

    fn settle(
        &self,
        git: &Git,
        vault: &Path,
        record: &mut RunRecord,
    ) -> Fallible<Option<ChangeSet>> {
        let mut files: Vec<ChangeFile> = Vec::new();
        let mut blocked: Vec<Blocked> = Vec::new();
        let mut commit: Vec<String> = Vec::new();
        // 쓴 경로 그대로와 실제 자리 둘 다 — 사람이 둔 폴더 심링크 너머에 쓴 새 파일도 엔진 것으로 본다
        let named: HashSet<String> = record
            .saw
            .iter()
            .flat_map(|p| {
                let real = fs::canonicalize(p)
                    .ok()
                    .and_then(|c| vault_rel_of(vault, &c.to_string_lossy()));
                [vault_rel_of(vault, p), real]
            })
            .flatten()
            .collect();
        // 무시 규칙부터 되돌린다 — 바뀐 규칙이 가린 새 파일이 아래 판정에 보이게. 규칙 파일은 누가 썼든 되돌린다
        for change in self.detect(git, vault, record)? {
            if is_ignore_file(&change.rel) {
                self.revert(git, vault, record, &change, true, &mut blocked);
            }
        }
        let changed = self.detect(git, vault, record)?;
        for change in &changed {
            let in_scope = !change.dir
                && change.how != How::Deleted
                && allowed_for_note(git, vault, &change.rel, record.ignored_only);
            if !in_scope {
                let engine_wrote = record.shell || named.contains(&change.rel);
                self.revert(git, vault, record, change, engine_wrote, &mut blocked);
                continue;
            }
            let Some(data) = read_or_none(&vault.join(&change.rel)) else {
                continue;
            };
            // 새 파일은 git 이 무시하지 않으면 커밋한다. 실행 전부터 있던 비추적 파일은 비추적으로 둔다 —
            // 되돌릴 원본이 커밋에 없어 스냅샷으로 되돌린다
            let tracked = change.tracked
                || (change.how == How::Created
                    && !ignored_by_git(git, vault, &change.rel).map_err(|e| e.to_string())?);
            if tracked {
                commit.push(change.rel.clone());
            }
            files.push(ChangeFile {
                rel: change.rel.clone(),
                kind: if change.how == How::Created {
                    ChangeKind::Created
                } else {
                    ChangeKind::Edited
                },
                tracked,
                after_hash: sha256(&data),
                state: None,
            });
        }
        let reported: HashSet<&str> = changed.iter().map(|c| c.rel.as_str()).collect();
        for path in &record.saw {
            match vault_rel_of(vault, path) {
                None => push_once(&mut blocked, Blocked::Outside { path: path.clone() }),
                Some(rel)
                    if !reported.contains(rel.as_str())
                        && !allowed_for_note(git, vault, &rel, false) =>
                {
                    push_once(&mut blocked, Blocked::DeniedTry { rel });
                }
                Some(_) => {}
            }
        }
        if let Err(err) = commit_paths(git, vault, &commit, &format!("note: {}", slug_of(&commit)))
        {
            eprintln!("[doki] note commit failed: {err}");
            blocked.push(Blocked::NotCommitted);
        }
        // 되돌리기에 쓸 사본은 바뀐 비추적 노트의 것뿐이다 — 나머지는 바로 지운다
        let needed: HashSet<&str> = files
            .iter()
            .filter(|f| !f.tracked && f.kind == ChangeKind::Edited)
            .map(|f| f.rel.as_str())
            .collect();
        let store = &self.shared.store;
        record.snapshots.retain(|rel| {
            if needed.contains(rel.as_str()) {
                return true;
            }
            remove_file(&store.snapshot_file(vault, &record.id, rel));
            false
        });
        if files.is_empty() && blocked.is_empty() {
            return Ok(None);
        }
        Ok(Some(ChangeSet {
            id: record.id.clone(),
            files,
            blocked,
            interrupted: None,
            undone: None,
            pruned: None,
        }))
    }

    fn finish_record(
        &self,
        git: &Git,
        vault: &Path,
        record: &mut RunRecord,
        interrupted: bool,
    ) -> Option<ChangeSet> {
        let mut changes = match self.settle(git, vault, record) {
            Ok(changes) => changes,
            Err(err) => {
                eprintln!("[doki] note run finish failed {}: {err}", record.id);
                Some(ChangeSet {
                    id: record.id.clone(),
                    files: Vec::new(),
                    blocked: vec![Blocked::Unchecked],
                    interrupted: None,
                    undone: None,
                    pruned: None,
                })
            }
        };
        let Some(changes) = changes.as_mut() else {
            self.drop_record(vault, &record.id);
            return None;
        };
        if interrupted {
            changes.interrupted = Some(true);
        }
        record.state = RunState::Done;
        record.changes = Some(changes.clone());
        if let Err(err) = self.shared.store.write_record(vault, record) {
            eprintln!(
                "[doki] could not record note run result {}: {err}",
                record.id
            );
            self.drop_record(vault, &record.id);
            changes.pruned = Some(true);
        }
        Some(changes.clone())
    }

    /// 앱이 실행 중에 꺼져 남은 실행을 마무리한다 — 대화마다 붙일 끊긴 변경 카드
    pub fn recover(&self, git: &Git, vault: &Path) -> Vec<(String, ChangeSet)> {
        let mut out = Vec::new();
        if !vault.join(".git").exists() {
            return out;
        }
        let (list, failed) = self.shared.store.read_all(vault);
        if failed > 0 {
            eprintln!("[doki] unreadable note run records exist; finishing only the readable ones");
        }
        let live = lock(&self.shared.live).clone();
        for mut record in list {
            if record.state != RunState::Running || live.contains(&record.id) {
                continue;
            }
            // 실행 전 상태를 다 적기 전에 꺼졌다 — 엔진은 아직 돌지 않았다. 판정하면 모든 비추적 파일이
            // 새것으로 보이므로 기록만 지운다
            if !record.captured {
                self.drop_record(vault, &record.id);
                continue;
            }
            let changes = self
                .finish_record(git, vault, &mut record, true)
                .unwrap_or_else(|| ChangeSet {
                    id: record.id.clone(),
                    files: Vec::new(),
                    blocked: Vec::new(),
                    interrupted: Some(true),
                    undone: None,
                    pruned: None,
                });
            out.push((record.conversation_id.clone(), changes));
        }
        out
    }

    /// 그 대화의 끝난 기록과 그 안의 파일 위치
    fn record_file(
        &self,
        vault: &Path,
        change_id: &str,
        conversation: &str,
        rel: &str,
    ) -> Option<(RunRecord, usize)> {
        let record = self.shared.store.read_record(vault, change_id)?;
        if record.state != RunState::Done || record.conversation_id != conversation {
            return None;
        }
        let at = record
            .changes
            .as_ref()?
            .files
            .iter()
            .position(|f| f.rel == rel)?;
        Some((record, at))
    }

    /// 추적 파일을 되돌리면 커밋이 생긴다 — 승인 대기·정리 중인 줄기에는 올리지 않는다
    fn commit_blocked(git: &Git, vault: &Path) -> Fallible<Option<NoteRefusal>> {
        if ingest_lock(vault).exists() {
            return Ok(Some(NoteRefusal::Busy));
        }
        let current = current_branch(git, vault).map_err(|e| e.to_string())?;
        if is_work_branch(&current) {
            return Ok(Some(NoteRefusal::Pending));
        }
        if current.is_empty() || mid_operation(git, vault).map_err(|e| e.to_string())? {
            return Ok(Some(NoteRefusal::Stuck));
        }
        Ok(None)
    }

    /// 답 전 내용 — 만든 파일은 빈 글, 추적 파일은 답 전 커밋, 비추적 노트는 실행 전 사본
    fn base_text(
        &self,
        git: &Git,
        vault: &Path,
        record: &RunRecord,
        file: &ChangeFile,
    ) -> Option<String> {
        if file.kind == ChangeKind::Created {
            return Some(String::new());
        }
        if file.tracked {
            return git
                .run(vault, &["show", &format!("{}:{}", record.base, file.rel)])
                .ok();
        }
        read_or_none(
            &self
                .shared
                .store
                .snapshot_file(vault, &record.id, &file.rel),
        )
        .map(|d| String::from_utf8_lossy(&d).into_owned())
    }

    /// 답이 쓴 그대로인 파일만 나눈다 — 사람이 고친 줄을 AI 가 고친 곳으로 보이지 않게
    fn review_of(
        &self,
        git: &Git,
        vault: &Path,
        record: &RunRecord,
        file: &ChangeFile,
    ) -> Result<(String, String, String), NoteRefusal> {
        if file.state.is_some() {
            return Err(NoteRefusal::Done);
        }
        let data = read_or_none(&vault.join(&file.rel)).ok_or(NoteRefusal::Edited)?;
        if sha256(&data) != file.after_hash {
            return Err(NoteRefusal::Edited);
        }
        let base = self
            .base_text(git, vault, record, file)
            .ok_or(NoteRefusal::NoBase)?;
        Ok((
            base,
            String::from_utf8_lossy(&data).into_owned(),
            file.after_hash.clone(),
        ))
    }

    fn review_ready(base: &str, text: &str, hash: String) -> HunkReview {
        let hunks = line_hunks(base, text)
            .into_iter()
            .map(|h| ChangeHunk {
                line: u32::try_from(h.start + 1).unwrap_or(u32::MAX),
                removed: h.removed,
                added: h.added,
            })
            .collect();
        HunkReview::Ready { hunks, hash }
    }

    /// 그 카드의 파일 하나를 고친 곳으로 나눈다
    pub fn review(
        &self,
        git: &Git,
        vault: &Path,
        change_id: &str,
        conversation: &str,
        rel: &str,
    ) -> HunkReview {
        let Some((record, at)) = self.record_file(vault, change_id, conversation, rel) else {
            return HunkReview::Unavailable {
                reason: NoteRefusal::Gone,
            };
        };
        let file = &record.changes.as_ref().expect("checked").files[at];
        match self.review_of(git, vault, &record, file) {
            Ok((base, text, hash)) => Self::review_ready(&base, &text, hash),
            Err(reason) => HunkReview::Unavailable { reason },
        }
    }

    /// 고친 곳 하나만 되돌린다 — 추적 파일이면 `undo:` 커밋. 전부 되돌리면 그 파일은 되돌린 것이 된다
    pub fn reject_hunk(&self, git: &Git, vault: &Path, pick: &HunkPick<'_>) -> HunkRejectOutcome {
        let HunkPick {
            change_id,
            conversation,
            rel,
            index,
            hash,
        } = *pick;
        let failed = |reason| HunkRejectOutcome::Failed { reason };
        let Some((mut record, at)) = self.record_file(vault, change_id, conversation, rel) else {
            return failed(NoteRefusal::Gone);
        };
        let file = record.changes.as_ref().expect("checked").files[at].clone();
        if file.tracked {
            match Self::commit_blocked(git, vault) {
                Ok(None) => {}
                Ok(Some(reason)) => return failed(reason),
                Err(err) => {
                    eprintln!("[doki] could not undo hunk {rel}: {err}");
                    return failed(NoteRefusal::Failed);
                }
            }
        }
        let (base, text, review_hash) = match self.review_of(git, vault, &record, &file) {
            Ok(found) => found,
            Err(reason) => return failed(reason),
        };
        let hunks = line_hunks(&base, &text);
        let Some(hunk) = hunks.get(index).filter(|_| review_hash == hash) else {
            return failed(NoteRefusal::Moved);
        };
        let full = vault.join(&file.rel);
        let next = revert_hunk(&text, hunk);
        let mut updated = file.clone();
        let written = if next == base {
            // 마지막 고친 곳 — 파일이 답 전으로 돌아갔다. 만든 파일은 지운다(통째 되돌리기와 같다)
            updated.state = Some(ChangeState::Undone);
            if file.kind == ChangeKind::Created {
                fs::remove_file(&full)
            } else {
                fs::write(&full, &next)
            }
        } else {
            updated.after_hash = sha256(next.as_bytes());
            fs::write(&full, &next)
        };
        if let Err(err) = written {
            eprintln!("[doki] could not undo hunk {rel}: {err}");
            return failed(NoteRefusal::Failed);
        }
        let changes = record.changes.as_mut().expect("checked");
        changes.files[at] = updated.clone();
        if file.tracked
            && let Err(err) = commit_paths(
                git,
                vault,
                std::slice::from_ref(&file.rel),
                &format!("undo: {}", slug_of(std::slice::from_ref(&file.rel))),
            )
        {
            eprintln!("[doki] hunk undo commit failed {rel}: {err}");
            changes.push_blocked(Blocked::UndoNotCommitted);
        }
        changes.undone = Some(changes.files.iter().all(|f| f.state.is_some()));
        let changes = changes.clone();
        if let Err(err) = self.shared.store.write_record(vault, &record) {
            // 새 해시를 못 남기면 다음 되돌리기가 이 파일을 "사람이 고친 것" 으로 읽는다 — 기록을 버린다
            eprintln!(
                "[doki] could not record hunk undo result {}: {err}",
                record.id
            );
            self.drop_record(vault, &record.id);
            return HunkRejectOutcome::Done {
                changes: ChangeSet {
                    pruned: Some(true),
                    ..changes
                },
                review: HunkReview::Unavailable {
                    reason: NoteRefusal::Gone,
                },
            };
        }
        let review = match self.review_of(git, vault, &record, &updated) {
            Ok((base, text, hash)) => Self::review_ready(&base, &text, hash),
            Err(reason) => HunkReview::Unavailable { reason },
        };
        HunkRejectOutcome::Done { changes, review }
    }

    /// 카드를 통째로 되돌린다 — 파일마다 따로 돌고, 어디서 멈춰도 진행 상태를 남긴다
    pub fn undo(
        &self,
        git: &Git,
        vault: &Path,
        change_id: &str,
        conversation: &str,
    ) -> NoteUndoOutcome {
        let failed = |reason| NoteUndoOutcome::Failed { reason };
        let Some(mut record) = self.shared.store.read_record(vault, change_id) else {
            return failed(NoteRefusal::Gone);
        };
        if record.state != RunState::Done
            || record.conversation_id != conversation
            || record.changes.is_none()
        {
            return failed(NoteRefusal::Gone);
        }
        let base = record.base.clone();
        let id = record.id.clone();
        let changes = record.changes.as_mut().expect("checked");
        if changes.files.iter().any(|f| f.state.is_none() && f.tracked) {
            match Self::commit_blocked(git, vault) {
                Ok(None) => {}
                Ok(Some(reason)) => return failed(reason),
                Err(err) => {
                    eprintln!("[doki] undo failed {change_id}: {err}");
                    return failed(NoteRefusal::Failed);
                }
            }
        }
        let mut commit: Vec<String> = Vec::new();
        let mut partial = false;
        for file in changes.files.iter_mut().filter(|f| f.state.is_none()) {
            let full = vault.join(&file.rel);
            if read_or_none(&full).is_none_or(|d| sha256(&d) != file.after_hash) {
                file.state = Some(ChangeState::Kept);
                continue;
            }
            let reverted = if file.kind == ChangeKind::Created {
                fs::remove_file(&full).map_err(|e| e.to_string())
            } else if file.tracked {
                git.run(vault, &["show", &format!("{base}:{}", file.rel)])
                    .map_err(|e| e.to_string())
                    .and_then(|text| fs::write(&full, text).map_err(|e| e.to_string()))
            } else {
                fs::copy(
                    self.shared.store.snapshot_file(vault, &id, &file.rel),
                    &full,
                )
                .map(|_| ())
                .map_err(|e| e.to_string())
            };
            match reverted {
                Ok(()) => {
                    if file.tracked {
                        commit.push(file.rel.clone());
                    }
                    file.state = Some(ChangeState::Undone);
                }
                Err(err) => {
                    eprintln!("[doki] could not revert file {}: {err}", file.rel);
                    partial = true;
                }
            }
        }
        if let Err(err) = commit_paths(git, vault, &commit, &format!("undo: {}", slug_of(&commit)))
        {
            eprintln!("[doki] undo commit failed: {err}");
            changes.push_blocked(Blocked::UndoNotCommitted);
        }
        if partial {
            changes.push_blocked(Blocked::UndoPartial);
        } else {
            changes.blocked.retain(|line| *line != Blocked::UndoPartial);
        }
        // 파일마다 state 가 남아 다음 요청은 남은 것만 본다 — 전부 끝났을 때만 카드를 닫는다
        changes.undone = Some(changes.files.iter().all(|f| f.state.is_some()));
        let changes = changes.clone();
        if let Err(err) = self.shared.store.write_record(vault, &record) {
            // 되돌린 결과를 못 남기면 다음 요청이 방금 되돌린 파일을 "사람이 고친 것" 으로 읽는다 — 기록을 버린다
            eprintln!("[doki] could not record undo result {id}: {err}");
            self.drop_record(vault, &id);
            return NoteUndoOutcome::Done {
                changes: ChangeSet {
                    pruned: Some(true),
                    ..changes
                },
            };
        }
        NoteUndoOutcome::Done { changes }
    }
}

impl NoteRun {
    pub fn id(&self) -> &str {
        &self.record.id
    }

    /// 승인 대기 중 — git 이 무시하는 경로만 쓸 수 있다
    pub fn ignored_only(&self) -> bool {
        self.record.ignored_only
    }

    /// 엔진이 알린 것을 기록에도 쌓는다 — 앱이 꺼져도 복구가 같은 근거를 쓴다
    fn remember(&self) {
        if let Err(err) = self.shared.store.write_record(&self.vault, &self.record) {
            eprintln!(
                "[doki] could not update note run record {}: {err}",
                self.record.id
            );
        }
    }

    /// 엔진이 쓰려던 경로(file-change)
    pub fn saw(&mut self, path: &str) {
        if self.record.saw.iter().any(|p| p == path) {
            return;
        }
        self.record.saw.push(path.to_string());
        self.remember();
    }

    /// 엔진이 부른 도구 — 쓴 파일을 알리지 않는 도구(셸)가 있었는지 본다
    pub fn used(&mut self, tool: &str) {
        if KNOWN_TOOLS.contains(&tool) || self.record.shell {
            return;
        }
        self.record.shell = true;
        self.remember();
    }

    /// 바뀐 파일 판정·되돌림·커밋 — 엔진이 실패·취소돼도 부른다. 아무 변화가 없으면 None
    pub fn finish(mut self, git: &Git) -> Option<ChangeSet> {
        let runs = NoteRuns {
            shared: Arc::clone(&self.shared),
        };
        let vault = self.vault.clone();
        // 도는 표식은 Drop 이 지운다 — 판정 중 패닉해도 남아 같은 프로세스의 복구를 막지 않게
        runs.finish_record(git, &vault, &mut self.record, false)
    }
}

impl Drop for NoteRun {
    /// 판정을 마쳤거나 판정 없이 버려졌다 — 후자면 기록이 running 으로 남아 복구가 마무리한다
    fn drop(&mut self) {
        lock(&self.shared.live).remove(&self.record.id);
    }
}

/// 기록이 지워진 카드를 표시한다 — 누르기 전에 "되돌릴 기록이 지워졌다" 를 보인다
pub fn mark_pruned(changes: &mut ChangeSet, has: impl Fn(&str) -> bool) {
    if changes.undone != Some(true) && !changes.files.is_empty() && !has(&changes.id) {
        changes.pruned = Some(true);
    }
}
