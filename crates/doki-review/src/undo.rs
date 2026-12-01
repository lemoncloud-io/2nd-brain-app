//! 방금 한 확정 병합을 되돌린다 — 작업 브랜치로 돌아가고 기본 브랜치를 병합 직전 커밋에 둔다.
//! 거절 정리 커밋은 작업 브랜치에 남으므로 승인 화면은 확정 직전 선택 그대로 다시 열린다.
//! 기본 브랜치의 마지막 커밋이 이 브랜치 병합이 아니거나(병합 뒤 편집·위키화가 있었다) 커밋 안 한 변경이 있거나
//! 팀 저장소가 이미 그 병합을 담고 있으면 아무것도 바꾸지 않는다. reset 없이 브랜치 포인터만 옮긴다

use std::path::Path;

use doki_git::{Git, GitError};
use doki_vault::{default_branch_of, is_work_branch};

use crate::{GitStep, ReviewFailure, UndoOutcome, git_failure};

fn read(git: &Git, vault: &Path, args: &[&str]) -> Result<String, GitError> {
    Ok(git.run(vault, args)?.trim().to_string())
}

/// 되돌릴 수 있으면 (기본 브랜치, 병합 직전 커밋) — 아무것도 바꾸지 않는다
fn plan(
    git: &Git,
    vault: &Path,
    branch: &str,
) -> Result<Result<(String, String), ReviewFailure>, GitError> {
    let Some(default_branch) = default_branch_of(git, vault)? else {
        return Ok(Err(ReviewFailure::NoDefaultBranch));
    };
    let default_branch = default_branch.to_string();
    if read(git, vault, &["branch", "--show-current"])? != default_branch {
        return Ok(Err(ReviewFailure::NoDraftToUndo));
    }
    let parents = read(git, vault, &["rev-list", "--parents", "-n", "1", "HEAD"])?;
    let mut ids = parents.split(' ').skip(1);
    let before = ids.next().unwrap_or_default().to_string();
    let merged = ids.next();
    let last_is_this_merge = read(git, vault, &["log", "-1", "--format=%s"])?
        == format!("merge: {branch}")
        && merged.is_some()
        && read(
            git,
            vault,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("refs/heads/{branch}"),
            ],
        )?
        .as_str()
            == merged.unwrap_or_default();
    if !last_is_this_merge {
        return Ok(Err(ReviewFailure::UndoMoved));
    }
    if !read(
        git,
        vault,
        &["status", "--porcelain", "--untracked-files=no"],
    )?
    .is_empty()
    {
        return Ok(Err(ReviewFailure::UnsavedVault));
    }
    // 이미 팀에 올라간 병합을 로컬에서만 되돌리면 다음 올리기가 거절된다.
    // 같은 커밋인지가 아니라 **포함되는지**를 본다 — 내 병합 뒤에 동료가 더 올렸으면 같지 않지만 이미 남에게 갔다
    let pushed = format!("refs/remotes/origin/{default_branch}");
    if !read(
        git,
        vault,
        &["for-each-ref", "--format=%(refname)", &pushed],
    )?
    .is_empty()
        && git
            .run(vault, &["merge-base", "--is-ancestor", "HEAD", &pushed])
            .is_ok()
    {
        return Ok(Err(ReviewFailure::UndoPushed));
    }
    Ok(Ok((default_branch, before)))
}

fn check(git: &Git, vault: &Path, branch: &str) -> Result<Result<(), ReviewFailure>, GitError> {
    let (default_branch, before) = match plan(git, vault, branch)? {
        Ok(found) => found,
        Err(reason) => return Ok(Err(reason)),
    };
    git.run(vault, &["checkout", "-q", branch])?;
    git.run(vault, &["branch", "-f", &default_branch, &before])?;
    Ok(Ok(()))
}

/// 지금 되돌릴 수 있나 — 아무것도 바꾸지 않는다. 팀 확인 요청을 닫기 전에 묻는다(닫은 뒤 거절되면 팀과 로컬이 어긋난다)
pub fn can_undo_merge(git: &Git, vault: &Path, branch: &str) -> Result<(), ReviewFailure> {
    if !is_work_branch(branch) {
        return Err(ReviewFailure::NotDraft);
    }
    match plan(git, vault, branch) {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(reason)) => Err(reason),
        Err(err) => Err(git_failure(GitStep::Unapply, err)),
    }
}

/// 방금 병합한 작업 브랜치를 승인 대기로 되돌린다
pub fn undo_merge(git: &Git, vault: &Path, branch: &str) -> UndoOutcome {
    if !is_work_branch(branch) {
        return UndoOutcome::Failed {
            reason: ReviewFailure::NotDraft,
        };
    }
    match check(git, vault, branch) {
        Ok(Ok(())) => UndoOutcome::Undone {
            branch: branch.to_string(),
        },
        Ok(Err(reason)) => UndoOutcome::Failed { reason },
        Err(err) => UndoOutcome::Failed {
            reason: git_failure(GitStep::Unapply, err),
        },
    }
}
