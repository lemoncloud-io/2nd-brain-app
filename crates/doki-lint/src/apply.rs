//! 합치기 받기·되돌리기 — 위키화처럼 작업 브랜치·승인 화면을 거치지 않는다: 제안을 받는 것이 승인이다(`merge-service.ts`).
//! 받으면 `edit: merge <지울> into <남길>` 커밋 하나 — 합친 글, aliases, 다른 문서의 링크, 지울 파일 삭제.
//! 바로 되돌리면 그 커밋을 거꾸로 적용한 `undo: merge <지울>` 커밋 하나. 그사이 다른 커밋이 생겼으면 거절한다.
//! ui-hangul-ignore: 개발자 주석

use std::fs;
use std::path::Path;

use doki_engine::FailReason;
use doki_engine::oneshot::ingest_lock;
use doki_git::{Git, GitError};
use doki_vault::{
    WriteRefusal, commit_blocked, default_branch_of, is_work_branch, resolve_in_vault, sha256_hex,
};
use doki_wiki::{parse_wiki_page, vault_doc_paths};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::merge::{
    AliasRefusal, AnswerFailure, MergePage, MergePlan, body_of, is_wiki_page_path, page_name,
    pick_keep, plan_merge,
};

const SUBJECT: &str = "edit: merge ";

/// 합치기 한쪽 — 받을 때 해시로 그사이 바뀌지 않았는지 본다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MergeSide {
    pub rel: String,
    pub title: String,
    pub text: String,
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MergeEditCount {
    pub rel: String,
    pub count: u32,
}

/// 합치기 제안 전 — 남길·지울 페이지와 링크를 고칠 문서(고칠 곳 수)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MergeDraft {
    pub keep: MergeSide,
    pub drop: MergeSide,
    pub edits: Vec<MergeEditCount>,
}

/// 합치기 제안 — 위 + 엔진이 합친 본문
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MergeProposal {
    pub keep: MergeSide,
    pub drop: MergeSide,
    pub edits: Vec<MergeEditCount>,
    pub body: String,
}

impl MergeProposal {
    pub fn new(draft: MergeDraft, body: String) -> Self {
        Self {
            keep: draft.keep,
            drop: draft.drop,
            edits: draft.edits,
            body,
        }
    }
}

/// 제안을 받는다 — 해시는 제안을 받은 때의 두 페이지
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MergeApplyInput {
    pub keep: String,
    pub drop: String,
    pub body: String,
    pub keep_hash: String,
    pub drop_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MergeApplied {
    pub commit: String,
    pub edited: u32,
}

/// 합치기 제안·받기·되돌리기가 안 된 이유 — 문장은 화면 사전이 만든다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum MergeFailure {
    NoVault,
    OnlyWiki,
    PageGone {
        name: String,
    },
    Same,
    /// 다른 보관함이 제안을 만들고 있다
    OtherVault,
    /// 무거운 작업 칸(점검·제안)이 차 있다
    Busy,
    /// 보관함을 쓰는 다른 일(위키화·확정·노트 쓰기)이 돈다
    Locked {
        holder: doki_vault::EditLock,
    },
    Stopped,
    Cli {
        code: String,
        detail: String,
    },
    Engine {
        reason: FailReason,
        detail: String,
    },
    Error {
        message: String,
    },
    AiUnreadable,
    AiCutOff,
    IngestBusy,
    NoHistory,
    NoDefaultBranch,
    DraftPending,
    TeamPending,
    ConflictPending,
    MidMerge,
    Stale,
    Untracked,
    Empty,
    Dirty,
    AliasFailed {
        why: AliasRefusal,
    },
    UndoMissing,
    UndoChanged,
    UndoUnsaved,
    /// 파일·git 실패 — 원문과, 돌리지 못한 파일
    Failed {
        detail: String,
        unrestored: Vec<String>,
    },
}

impl From<GitError> for MergeFailure {
    fn from(err: GitError) -> Self {
        Self::Failed {
            detail: err.to_string(),
            unrestored: Vec::new(),
        }
    }
}

impl From<std::io::Error> for MergeFailure {
    fn from(err: std::io::Error) -> Self {
        Self::Failed {
            detail: err.to_string(),
            unrestored: Vec::new(),
        }
    }
}

impl From<AnswerFailure> for MergeFailure {
    fn from(failure: AnswerFailure) -> Self {
        match failure {
            AnswerFailure::Stopped => Self::Stopped,
            AnswerFailure::Engine { reason, detail } => Self::Engine { reason, detail },
            AnswerFailure::Error { message } => Self::Error { message },
            AnswerFailure::Unreadable => Self::AiUnreadable,
            AnswerFailure::CutOff => Self::AiCutOff,
        }
    }
}

fn read_side(vault: &Path, rel: &str) -> Result<MergeSide, MergeFailure> {
    if !is_wiki_page_path(rel) {
        return Err(MergeFailure::OnlyWiki);
    }
    let full = resolve_in_vault(vault, rel).ok_or(MergeFailure::OnlyWiki)?;
    if !full.exists() {
        return Err(MergeFailure::PageGone {
            name: page_name(rel),
        });
    }
    let text = fs::read_to_string(&full)?;
    Ok(MergeSide {
        rel: rel.to_string(),
        title: parse_wiki_page(rel, &text).title,
        hash: sha256_hex(&text),
        text,
    })
}

/// 합칠 두 페이지 — 대소문자만 다른 두 경로는 대소문자를 가리지 않는 디스크에서 한 파일이다.
/// 그대로 합치면 남길 글을 쓰고 같은 파일을 지운다
fn read_pair(vault: &Path, a: &str, b: &str) -> Result<(MergeSide, MergeSide), MergeFailure> {
    let a = read_side(vault, a)?;
    let b = read_side(vault, b)?;
    let real = |rel: &str| fs::canonicalize(vault.join(rel));
    if real(&a.rel)? == real(&b.rel)? {
        return Err(MergeFailure::Same);
    }
    Ok((a, b))
}

/// 링크를 고칠 수 있는 문서 전부 — 위키·프로젝트 등 문서 루트의 마크다운
fn read_docs(vault: &Path) -> Result<Vec<MergePage>, MergeFailure> {
    let mut docs = Vec::new();
    for (full, rel) in vault_doc_paths(vault)? {
        let text = fs::read_to_string(&full)?;
        let page = parse_wiki_page(&rel, &text);
        docs.push(MergePage {
            rel,
            slug: page.slug,
            title: page.title,
            text,
        });
    }
    Ok(docs)
}

/// 두 페이지를 문서 목록에서 찾는다 — 링크를 고칠 글과 같은 때 읽은 글을 쓴다
fn page_in(docs: &[MergePage], side: &MergeSide) -> MergePage {
    docs.iter()
        .find(|d| d.rel == side.rel)
        .cloned()
        .unwrap_or_else(|| MergePage {
            rel: side.rel.clone(),
            slug: parse_wiki_page(&side.rel, &side.text).slug,
            title: side.title.clone(),
            text: side.text.clone(),
        })
}

/// `git check-ignore` — 0 = 무시, 1 = 추적 대상
fn ignored(git: &Git, vault: &Path, rel: &str) -> Result<bool, GitError> {
    match git.run(vault, &["check-ignore", "-q", "--", rel]) {
        Ok(_) => Ok(true),
        Err(GitError::Failed { code: Some(1), .. }) => Ok(false),
        Err(err) => Err(err),
    }
}

/// git 이 무시하는 문서는 커밋에 못 실어 고치지 않는다 — 되돌리기가 그 파일을 못 되돌린다
fn plan(
    git: &Git,
    vault: &Path,
    docs: &[MergePage],
    keep: &MergeSide,
    drop: &MergeSide,
    body: &str,
) -> Result<MergePlan, MergeFailure> {
    let mut result = plan_merge(&page_in(docs, keep), &page_in(docs, drop), docs, body)
        .map_err(|why| MergeFailure::AliasFailed { why })?;
    let mut kept = Vec::new();
    for edit in result.edits {
        if !ignored(git, vault, &edit.rel)? {
            kept.push(edit);
        }
    }
    result.edits = kept;
    Ok(result)
}

/// 두 페이지를 읽고 남길 쪽을 고른다 — 더 많이 가리켜지는 쪽이 남아 고칠 링크가 적다
pub fn read_merge_pair(
    git: &Git,
    vault: &Path,
    rel_a: &str,
    rel_b: &str,
) -> Result<MergeDraft, MergeFailure> {
    let (a, b) = read_pair(vault, rel_a, rel_b)?;
    let docs = read_docs(vault)?;
    let (page_a, page_b) = (page_in(&docs, &a), page_in(&docs, &b));
    let (picked, _) = pick_keep(&page_a, &page_b, &docs);
    let (keep, drop) = if picked.rel == a.rel { (a, b) } else { (b, a) };
    let edits = plan(git, vault, &docs, &keep, &drop, body_of(&keep.text))?
        .edits
        .into_iter()
        .map(|e| MergeEditCount {
            rel: e.rel,
            count: e.count,
        })
        .collect();
    Ok(MergeDraft { keep, drop, edits })
}

/// 편집 저장과 같은 거절 — 위키화 중·작업 브랜치·받기 충돌. 기록이 없는 보관함은 되돌릴 수 없어 합치지 않는다
fn blocked(git: &Git, vault: &Path) -> Result<(), MergeFailure> {
    if ingest_lock(vault).exists() {
        return Err(MergeFailure::IngestBusy);
    }
    if !vault.join(".git").exists() {
        return Err(MergeFailure::NoHistory);
    }
    if default_branch_of(git, vault)?.is_none() {
        return Err(MergeFailure::NoDefaultBranch);
    }
    let current = git.run(vault, &["branch", "--show-current"])?;
    let current = current.trim();
    if current.is_empty() || is_work_branch(current) {
        return Err(if is_work_branch(current) {
            MergeFailure::DraftPending
        } else {
            MergeFailure::TeamPending
        });
    }
    match commit_blocked(git, vault)? {
        Some(WriteRefusal::ConflictPending) => Err(MergeFailure::ConflictPending),
        Some(_) => Err(MergeFailure::MidMerge),
        None => Ok(()),
    }
}

fn run_with<'a>(head: &[&'a str], paths: &'a [String]) -> Vec<&'a str> {
    let mut args = head.to_vec();
    args.extend(paths.iter().map(String::as_str));
    args
}

fn head_of(git: &Git, vault: &Path) -> Result<String, GitError> {
    Ok(git.run(vault, &["rev-parse", "HEAD"])?.trim().to_string())
}

pub fn apply_merge(
    git: &Git,
    vault: &Path,
    input: &MergeApplyInput,
) -> Result<MergeApplied, MergeFailure> {
    blocked(git, vault)?;
    let (keep, drop) = read_pair(vault, &input.keep, &input.drop)?;
    if keep.hash != input.keep_hash || drop.hash != input.drop_hash {
        return Err(MergeFailure::Stale);
    }
    if ignored(git, vault, &keep.rel)? || ignored(git, vault, &drop.rel)? {
        return Err(MergeFailure::Untracked);
    }
    if input.body.trim().is_empty() {
        return Err(MergeFailure::Empty);
    }
    // 링크는 지금 디스크 기준으로 다시 고친다 — 제안을 보는 사이 다른 문서가 바뀌었어도 그 글 위에 고친다
    let result = plan(git, vault, &read_docs(vault)?, &keep, &drop, &input.body)?;
    let paths: Vec<String> = std::iter::once(keep.rel.clone())
        .chain(result.edits.iter().map(|e| e.rel.clone()))
        .collect();
    let mut all = paths.clone();
    all.push(drop.rel.clone());
    // 쓰기 전에 본다 — 기록에 없거나 저장 안 한 변경이 있는 파일이 섞이면 커밋이 실패하거나 남의 변경까지 싣는다
    let dirty = git.run(
        vault,
        &run_with(
            &["--literal-pathspecs", "status", "--porcelain", "--"],
            &all,
        ),
    )?;
    if !dirty.trim().is_empty() {
        return Err(MergeFailure::Dirty);
    }
    let write = || -> Result<(), MergeFailure> {
        let put = |rel: &str, text: &str| -> Result<(), MergeFailure> {
            let full = resolve_in_vault(vault, rel).ok_or_else(|| MergeFailure::Failed {
                detail: format!("path outside the vault: {rel}"),
                unrestored: Vec::new(),
            })?;
            fs::write(full, text)?;
            Ok(())
        };
        put(&keep.rel, &result.keep_text)?;
        for edit in &result.edits {
            put(&edit.rel, &edit.text)?;
        }
        git.run(
            vault,
            &run_with(&["--literal-pathspecs", "add", "--"], &paths),
        )?;
        git.run(vault, &["--literal-pathspecs", "rm", "-q", "--", &drop.rel])?;
        let message = format!(
            "{SUBJECT}{} into {}",
            page_name(&drop.rel),
            page_name(&keep.rel)
        );
        let identity = git.identity();
        let mut commit: Vec<&str> = identity.iter().map(String::as_str).collect();
        commit.extend(["--literal-pathspecs", "commit", "-q", "-m", &message, "--"]);
        commit.extend(all.iter().map(String::as_str));
        git.run(vault, &commit)?;
        Ok(())
    };
    if let Err(err) = write() {
        return Err(restore_after(git, vault, &all, err));
    }
    Ok(MergeApplied {
        commit: head_of(git, vault)?,
        edited: result.edits.len() as u32,
    })
}

/// 쓰다 실패했다 — 이 파일들을 맨 위 커밋 상태로 돌린다(쓰기 전에 깨끗한 것을 확인한 파일들이다).
/// 돌리기마저 실패하면 그 파일을 원래 실패에 붙인다 — 반쯤 바뀐 채라는 것을 사람이 알아야 한다
fn restore_after(git: &Git, vault: &Path, paths: &[String], cause: MergeFailure) -> MergeFailure {
    let mut failed = Vec::new();
    for rel in paths {
        let restore = || -> Result<(), MergeFailure> {
            git.run(vault, &["--literal-pathspecs", "reset", "-q", "--", rel])?;
            let in_head = !git
                .run(
                    vault,
                    &[
                        "--literal-pathspecs",
                        "ls-tree",
                        "--name-only",
                        "HEAD",
                        "--",
                        rel,
                    ],
                )?
                .trim()
                .is_empty();
            if in_head {
                git.run(
                    vault,
                    &["--literal-pathspecs", "checkout", "HEAD", "--", rel],
                )?;
            } else {
                match fs::remove_file(vault.join(rel)) {
                    Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                        return Err(err.into());
                    }
                    _ => {}
                }
            }
            Ok(())
        };
        if let Err(err) = restore() {
            eprintln!("[doki] could not restore {rel} after merge failure: {err:?}");
            failed.push(rel.clone());
        }
    }
    match cause {
        MergeFailure::Failed { detail, .. } => MergeFailure::Failed {
            detail,
            unrestored: failed,
        },
        other if failed.is_empty() => other,
        other => MergeFailure::Failed {
            detail: format!("{other:?}"),
            unrestored: failed,
        },
    }
}

fn is_full_sha(commit: &str) -> bool {
    commit.len() == 40
        && commit
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// 바로 되돌리기 — 합친 커밋이 아직 맨 위일 때만. 그 뒤 커밋이 있으면 거꾸로 적용이 엉킬 수 있어 거절한다.
/// 돌려주는 값은 되돌린 커밋
pub fn undo_merge(git: &Git, vault: &Path, commit: &str) -> Result<String, MergeFailure> {
    blocked(git, vault)?;
    if !is_full_sha(commit) {
        return Err(MergeFailure::UndoMissing);
    }
    if head_of(git, vault)? != commit {
        return Err(MergeFailure::UndoChanged);
    }
    let subject = git.run(vault, &["log", "-1", "--format=%s", commit])?;
    let subject = subject.trim();
    let Some(names) = subject.strip_prefix(SUBJECT) else {
        return Err(MergeFailure::UndoMissing);
    };
    let paths: Vec<String> = git
        .run(vault, &["show", "--name-only", "-z", "--format=", commit])?
        .split('\0')
        .map(|p| p.trim_start_matches('\n'))
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect();
    // 실패하면 이 파일들을 맨 위 상태로 돌린다 — 그 전에 저장 안 한 변경이 섞여 있으면 그것까지 지우게 되므로 먼저 거절한다
    let dirty = git.run(
        vault,
        &run_with(
            &["--literal-pathspecs", "status", "--porcelain", "--"],
            &paths,
        ),
    )?;
    if !dirty.trim().is_empty() {
        return Err(MergeFailure::UndoUnsaved);
    }
    let drop = names.split(" into ").next().unwrap_or(names);
    let message = format!("undo: merge {drop}");
    let revert = || -> Result<(), MergeFailure> {
        git.run(vault, &["revert", "--no-commit", commit])?;
        let identity = git.identity();
        let mut args: Vec<&str> = identity.iter().map(String::as_str).collect();
        args.extend(["--literal-pathspecs", "commit", "-q", "-m", &message, "--"]);
        args.extend(paths.iter().map(String::as_str));
        git.run(vault, &args)?;
        Ok(())
    };
    if let Err(err) = revert() {
        // 진행 중인 거꾸로 적용이 없으면 지울 상태가 없다
        let _ = git.run(vault, &["revert", "--quit"]);
        return Err(restore_after(git, vault, &paths, err));
    }
    Ok(head_of(git, vault)?)
}
