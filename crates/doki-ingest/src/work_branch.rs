//! 위키화 전후 볼트 git 확인(Electron 판 `work-branch.ts`) — 앱 레인은 작업 브랜치를 만들고 커밋까지만 한다.
//! 실행 전 상태를 고정하고(기본 브랜치 머리) 실행 후 계약(기본 브랜치 무변경·작업 브랜치·커밋 하나 이상·대기함 비움)을 확인한다.
//! ui-hangul-ignore: 개발자 주석

use std::fs;
use std::path::Path;

use doki_git::Git;
use doki_vault::{default_branch_of, is_work_branch};

use crate::{Fallible, IngestFailure};

/// 실행 전 고정한 것 — 기본 브랜치 이름과 그 머리
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngestBase {
    pub default_branch: String,
    pub head: String,
}

pub(crate) fn git_out(git: &Git, vault: &Path, args: &[&str]) -> Fallible<String> {
    Ok(git.run(vault, args)?.trim().to_string())
}

/// 대기함 자료 — 숨김 파일(.gitkeep·.DS_Store)은 처리 대상이 아니다. 이름순(옛 판 readdir)
pub fn pending_clippings(vault: &Path) -> Fallible<Vec<String>> {
    let mut names: Vec<String> = fs::read_dir(vault.join("Clippings"))?
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.'))
        .collect();
    names.sort();
    Ok(names)
}

/// 기본 브랜치가 아닌 곳 — 앱 작업 브랜치면 승인 대기, 아니면 팀이 확인 중인 작업
pub fn not_on_default(current: &str) -> IngestFailure {
    if is_work_branch(current) {
        IngestFailure::DraftPending
    } else {
        IngestFailure::TeamPending
    }
}

/// 시작해도 되나 — 기본 브랜치 위·대기함에 자료. 되면 그 머리를 고정한다
pub fn prepare_ingest(git: &Git, vault: &Path) -> Fallible<Result<IngestBase, IngestFailure>> {
    let Some(default_branch) = default_branch_of(git, vault)? else {
        return Ok(Err(IngestFailure::NoDefaultBranch));
    };
    let current = git_out(git, vault, &["branch", "--show-current"])?;
    if current != default_branch {
        return Ok(Err(not_on_default(&current)));
    }
    if pending_clippings(vault)?.is_empty() {
        return Ok(Err(IngestFailure::NothingQueued));
    }
    let head = git_out(git, vault, &["rev-parse", default_branch])?;
    Ok(Ok(IngestBase {
        default_branch: default_branch.to_string(),
        head,
    }))
}

/// 실행 뒤 계약 — 기본 브랜치 머리 그대로·작업 브랜치 위·고정한 머리 뒤 커밋 하나 이상·대기함 비움
pub fn check_ingest_result(
    git: &Git,
    vault: &Path,
    base: &IngestBase,
) -> Fallible<Result<String, IngestFailure>> {
    if git_out(git, vault, &["rev-parse", &base.default_branch])? != base.head {
        return Ok(Err(IngestFailure::WikiMoved {
            default_branch: base.default_branch.clone(),
        }));
    }
    let branch = git_out(git, vault, &["branch", "--show-current"])?;
    if !is_work_branch(&branch) {
        return Ok(Err(IngestFailure::NotCollected));
    }
    let range = format!("{}..{branch}", base.head);
    let count: u64 = git_out(git, vault, &["rev-list", "--count", &range])?
        .parse()
        .unwrap_or(0);
    if count < 1 {
        return Ok(Err(IngestFailure::NoPages));
    }
    let left = pending_clippings(vault)?;
    if !left.is_empty() {
        return Ok(Err(IngestFailure::Leftover { names: left }));
    }
    Ok(Ok(branch))
}
