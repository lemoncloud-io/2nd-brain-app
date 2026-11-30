//! 승인 목록 — 작업 브랜치와 기본 브랜치의 차이를 페이지와 부속 변경으로 나눈다

use std::path::Path;

use doki_git::{Git, GitError};
use doki_vault::{default_branch_of, is_work_branch};
use doki_wiki::{Collator, LINT_EXEMPT};

use crate::{PageStatus, ReviewChange, ReviewFailure, ReviewListing, ReviewPage};

pub(crate) const TOPICS_DIR: &str = "wiki/topics/";

/// -z 출력이라 한글·공백 파일명이 따옴표로 감싸이지 않는다. R/C 는 원래 경로·새 경로 순서다
pub(crate) fn parse_name_status(output: &str) -> Vec<ReviewChange> {
    let fields: Vec<&str> = output.split('\0').collect();
    let mut changes = Vec::new();
    let mut i = 0;
    while i + 1 < fields.len() {
        let status: String = fields[i].chars().take(1).collect();
        if status == "R" || status == "C" {
            changes.push(ReviewChange {
                status,
                from: Some(fields[i + 1].to_string()),
                path: fields.get(i + 2).copied().unwrap_or_default().to_string(),
            });
            i += 3;
        } else {
            changes.push(ReviewChange {
                status,
                path: fields[i + 1].to_string(),
                from: None,
            });
            i += 2;
        }
    }
    changes
}

/// 승인 목록에 보이는 위키 문서 — 구조 페이지(INDEX·TOPIC_MAP·VAULT_MEMORY)와 토픽은 빠진다
pub(crate) fn is_page(path: &str) -> bool {
    path.starts_with("wiki/")
        && path.ends_with(".md")
        && !LINT_EXEMPT.contains(&path)
        && !path.starts_with(TOPICS_DIR)
}

pub(crate) fn slug_of(path: &str) -> String {
    let base = path.rsplit('/').next().unwrap_or(path);
    base.strip_suffix(".md").unwrap_or(base).to_string()
}

fn listing(git: &Git, vault: &Path) -> Result<Result<ReviewListing, ReviewFailure>, GitError> {
    let Some(default_branch) = default_branch_of(git, vault)? else {
        return Ok(Err(ReviewFailure::NoDefaultBranch));
    };
    let branch = git
        .run(vault, &["branch", "--show-current"])?
        .trim()
        .to_string();
    if !is_work_branch(&branch) {
        return Ok(Err(ReviewFailure::Idle));
    }
    let range = format!("{default_branch}...HEAD");
    let diff = git.run(vault, &["diff", "--name-status", "-z", &range])?;
    let mut pages = Vec::new();
    let mut others = Vec::new();
    for change in parse_name_status(&diff) {
        let status = match change.status.as_str() {
            "A" => Some(PageStatus::Added),
            "M" => Some(PageStatus::Modified),
            _ => None,
        };
        match status {
            Some(status) if is_page(&change.path) => pages.push(ReviewPage {
                slug: slug_of(&change.path),
                path: change.path,
                status,
            }),
            _ => others.push(change),
        }
    }
    let collator = Collator::new();
    pages.sort_by(|a, b| collator.cmp(&a.path, &b.path));
    Ok(Ok(ReviewListing {
        branch,
        default_branch: default_branch.to_string(),
        pages,
        others,
    }))
}

/// 지금 작업 브랜치의 승인 목록. 작업 브랜치가 아니면 `Idle`(빈 상태)
pub fn list_pages(git: &Git, vault: &Path) -> Result<ReviewListing, ReviewFailure> {
    listing(git, vault).unwrap_or_else(|err| Err(crate::git_failure(crate::GitStep::Apply, err)))
}
