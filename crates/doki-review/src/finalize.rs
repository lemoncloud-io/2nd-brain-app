//! 확정 — 거절한 페이지를 결정론으로 정리(에이전트를 다시 부르지 않는다, vault-ingest-agent.md § 페이지 거절 정리)하고
//! 병합 전 검증을 통과해야만 기본 브랜치에 병합한다

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use doki_git::{Git, GitError};
use doki_ingest::prepare::save_edits;
use doki_verify::{VerifyLane, VerifyOutcome, verify_vault, write_volume_line};
use regex::Regex;

use crate::listing::{TOPICS_DIR, is_page, list_pages};
use crate::{FinalizeOutcome, GitStep, ReviewChange, ReviewFailure, ReviewPage, git_failure};

/// 합칠 때 링크 줄을 고쳐 쓰는 파일 — 토픽 페이지는 따로 훑는다
const LINK_FILES: [&str; 2] = ["wiki/INDEX.md", "wiki/TOPIC_MAP.md"];
const RUNS_DIR: &str = "outputs/runs/";
const APPEND_ONLY_DIRS: [&str; 2] = ["raw/", "archive/"];
const DROPPED_HEADING: &str = "## Dropped / Issues";
const MEMORY_FILE: &str = "wiki/VAULT_MEMORY.md";

static INGEST_KIND: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^kind:\s*ingest\s*$").expect("valid kind pattern"));

fn in_append_only(path: Option<&str>) -> bool {
    path.is_some_and(|p| APPEND_ONLY_DIRS.iter().any(|dir| p.starts_with(dir)))
}

/// [[slug]]·[[wiki/slug]]·[[dir/slug]] + #heading·|별칭(표 안의 \| 포함). [[slugger]] 같은 다른 이름은 제외
fn link_pattern(page: &ReviewPage) -> Regex {
    let rel = page
        .path
        .strip_prefix("wiki/")
        .and_then(|p| p.strip_suffix(".md"))
        .unwrap_or(&page.path);
    let mut names: Vec<String> = Vec::new();
    for name in [page.slug.clone(), rel.to_string(), format!("wiki/{rel}")] {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let names = names
        .iter()
        .map(|n| regex::escape(n))
        .collect::<Vec<_>>()
        .join("|");
    Regex::new(&format!(
        r"\[\[(?:{names})(?:#[^\]|]*)?(?:\\?\|[^\]]*)?\]\]"
    ))
    .expect("escaped names make a valid pattern")
}

fn link_files(vault: &Path) -> Vec<String> {
    let mut files: Vec<String> = LINK_FILES.iter().map(|s| (*s).to_string()).collect();
    if let Ok(entries) = fs::read_dir(vault.join(TOPICS_DIR)) {
        let mut topics: Vec<String> = entries
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|name| name.ends_with(".md"))
            .map(|name| format!("{TOPICS_DIR}{name}"))
            .collect();
        topics.sort();
        files.extend(topics);
    }
    files
        .into_iter()
        .filter(|rel| vault.join(rel).is_file())
        .collect()
}

/// 기본 브랜치에 있던 줄 — 기본 브랜치에 없는 파일(이번 실행이 만든 토픽 등)은 빈 집합
fn lines_on_branch(git: &Git, vault: &Path, branch: &str, rel: &str) -> HashSet<String> {
    git.run(vault, &["show", &format!("{branch}:{rel}")])
        .map(|text| text.split('\n').map(str::to_string).collect())
        .unwrap_or_default()
}

/// 이번 실행이 추가한 링크 줄만 지운다 — 기본 브랜치에 원래 있던 줄(수정 페이지의 기존 INDEX 항목 등)은 남긴다
fn remove_link_lines(
    git: &Git,
    vault: &Path,
    default_branch: &str,
    rejected: &[&ReviewPage],
) -> std::io::Result<()> {
    let patterns: Vec<Regex> = rejected.iter().map(|p| link_pattern(p)).collect();
    for rel in link_files(vault) {
        let file = vault.join(&rel);
        let text = fs::read_to_string(&file)?;
        let lines: Vec<&str> = text.split('\n').collect();
        let original = lines_on_branch(git, vault, default_branch, &rel);
        let kept: Vec<&str> = lines
            .iter()
            .copied()
            .filter(|line| original.contains(*line) || !patterns.iter().any(|p| p.is_match(line)))
            .collect();
        if kept.len() != lines.len() {
            fs::write(&file, kept.join("\n"))?;
        }
    }
    Ok(())
}

/// 이번 실행이 만든 주제 페이지가 거절로 가리키는 페이지 없이 남으면 지운다 — 그 주제를 가리키는 링크 줄도
/// (점검이 "연결된 문서가 없는 주제" 로 잡았다, 2026-12-01). 기본 브랜치에 있던 주제 페이지는 비어도 둔다
fn drop_emptied_new_topics(git: &Git, vault: &Path, default_branch: &str) -> std::io::Result<()> {
    let Ok(entries) = fs::read_dir(vault.join(TOPICS_DIR)) else {
        return Ok(());
    };
    let mut dropped: Vec<String> = Vec::new();
    for name in entries
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
    {
        let Some(stem) = name.strip_suffix(".md") else {
            continue;
        };
        let rel = format!("{TOPICS_DIR}{name}");
        let existed = git
            .run(
                vault,
                &["cat-file", "-e", &format!("{default_branch}:{rel}")],
            )
            .is_ok();
        let text = fs::read_to_string(vault.join(&rel))?;
        if existed || text[doki_wiki::frontmatter_length(&text)..].contains("[[") {
            continue;
        }
        fs::remove_file(vault.join(&rel))?;
        dropped.push(stem.to_string());
    }
    if dropped.is_empty() {
        return Ok(());
    }
    let pages: Vec<ReviewPage> = dropped
        .iter()
        .map(|stem| ReviewPage {
            path: format!("{TOPICS_DIR}{stem}.md"),
            slug: format!("topics/{stem}"),
            status: crate::PageStatus::Added,
        })
        .collect();
    let refs: Vec<&ReviewPage> = pages.iter().collect();
    remove_link_lines(git, vault, default_branch, &refs)
}

fn run_log_of(vault: &Path, changes: &[ReviewChange]) -> std::io::Result<Option<String>> {
    for change in changes {
        if (change.status == "A" || change.status == "M")
            && change.path.starts_with(RUNS_DIR)
            && change.path.ends_with(".md")
            && INGEST_KIND.is_match(&fs::read_to_string(vault.join(&change.path))?)
        {
            return Ok(Some(change.path.clone()));
        }
    }
    Ok(None)
}

/// run-log § Dropped / Issues 끝에 `- 거절됨: <slug>` 를 붙인다. 절이 없으면 만든다
fn note_rejections(vault: &Path, run_log: &str, rejected: &[&ReviewPage]) -> std::io::Result<()> {
    let file = vault.join(run_log);
    let text = fs::read_to_string(&file)?;
    // ui-hangul-ignore: 볼트 run-log 본문 — 화면 문구가 아니다
    let lines = rejected
        .iter()
        .map(|p| format!("- 거절됨: {}", p.slug))
        .collect::<Vec<_>>()
        .join("\n");
    let Some(start) = text.find(DROPPED_HEADING) else {
        return fs::write(
            &file,
            format!("{}\n\n{DROPPED_HEADING}\n\n{lines}\n", text.trim_end()),
        );
    };
    let after = start + DROPPED_HEADING.len();
    let end = text[after..]
        .find("\n## ")
        .map_or(text.len(), |i| after + i);
    fs::write(
        &file,
        format!("{}\n{lines}\n{}", text[..end].trim_end(), &text[end..]),
    )
}

/// 이전 확정이 정리 커밋까지 하고 검증에서 멈췄으면 그 페이지는 이미 diff 에서 빠져 있다 — 다시 거절해도 할 일이 없다
fn already_cleaned(git: &Git, vault: &Path, default_branch: &str, path: &str) -> bool {
    is_page(path)
        && git
            .run(
                vault,
                &[
                    "diff",
                    "--name-only",
                    &format!("{default_branch}...HEAD"),
                    "--",
                    path,
                ],
            )
            .is_ok_and(|out| out.trim().is_empty())
}

fn commit(git: &Git, vault: &Path, tail: &[&str]) -> Result<String, GitError> {
    let identity = git.identity();
    let mut args: Vec<&str> = identity.iter().map(String::as_str).collect();
    args.extend_from_slice(tail);
    git.run(vault, &args)
}

/// 옛 보관함은 VAULT_MEMORY 에 볼륨 줄을 적어 두고, 검증은 그 줄이 실행 기록의 파생값과 같기를 요구한다.
/// 거절로 노트 수가 바뀌어도 맞도록 검증 직전에 다시 계산한다
fn refresh_volume_line(git: &Git, vault: &Path, today: &str) -> Result<(), Failure> {
    write_volume_line(vault, today)?;
    if !git
        .run(vault, &["status", "--porcelain", "--", MEMORY_FILE])?
        .trim()
        .is_empty()
    {
        git.run(vault, &["add", "--", MEMORY_FILE])?;
        commit(
            git,
            vault,
            &["commit", "-q", "-m", "chore: refresh vault volume line"],
        )?;
    }
    Ok(())
}

/// 정리·병합 중 멈춘 원인 — 원문만 남긴다
#[derive(Debug)]
struct Failure(String);

impl From<GitError> for Failure {
    fn from(err: GitError) -> Self {
        Self(err.to_string())
    }
}

impl From<std::io::Error> for Failure {
    fn from(err: std::io::Error) -> Self {
        Self(err.to_string())
    }
}

impl From<doki_ingest::Oops> for Failure {
    fn from(err: doki_ingest::Oops) -> Self {
        Self(err.0)
    }
}

/// 거절할 페이지 경로를 받는다. 나머지는 승인이다. 검증은 번들 검증기(위키화 레인)
pub fn finalize(
    git: &Git,
    vault: &Path,
    rejected_paths: &[String],
    today: &str,
) -> FinalizeOutcome {
    finalize_with(git, vault, rejected_paths, today, |git, vault, base| {
        verify_vault(git, vault, base, VerifyLane::Ingest)
    })
}

/// `finalize` — 검증을 갈아 끼울 수 있다(테스트)
pub fn finalize_with(
    git: &Git,
    vault: &Path,
    rejected_paths: &[String],
    today: &str,
    verify: impl FnOnce(&Git, &Path, &str) -> VerifyOutcome,
) -> FinalizeOutcome {
    let listing = match list_pages(git, vault) {
        Ok(listing) => listing,
        Err(reason) => return FinalizeOutcome::Failed { reason },
    };

    // raw/·archive/ 에서 나가거나 거기 있던 파일을 고친 변경만 막는다. 밖에서 들어온 이동·복사
    // (위키화가 커밋된 Clippings/ 원문을 raw/ 로 옮기면 git 은 R 로 본다)는 추가다
    let raw_changes: Vec<String> = listing
        .others
        .iter()
        .filter(|c| {
            in_append_only(c.from.as_deref())
                || (in_append_only(Some(&c.path)) && !["A", "R", "C"].contains(&c.status.as_str()))
        })
        .map(|c| match &c.from {
            Some(from) => format!("{} {from} \u{2192} {}", c.status, c.path),
            None => format!("{} {}", c.status, c.path),
        })
        .collect();
    if !raw_changes.is_empty() {
        return FinalizeOutcome::Failed {
            reason: ReviewFailure::RawChanged {
                changes: raw_changes,
            },
        };
    }
    let unknown: Vec<String> = rejected_paths
        .iter()
        .filter(|path| {
            !listing.pages.iter().any(|p| &p.path == *path)
                && !already_cleaned(git, vault, &listing.default_branch, path)
        })
        .cloned()
        .collect();
    if !unknown.is_empty() {
        return FinalizeOutcome::Failed {
            reason: ReviewFailure::UnknownReject { paths: unknown },
        };
    }

    let rejected: Vec<&ReviewPage> = listing
        .pages
        .iter()
        .filter(|p| rejected_paths.contains(&p.path))
        .collect();
    match edited_by_hand(git, vault, &listing.default_branch, &rejected) {
        Ok(pages) if !pages.is_empty() => {
            return FinalizeOutcome::Failed {
                reason: ReviewFailure::EditedReject { pages },
            };
        }
        Ok(_) => {}
        Err(err) => {
            return FinalizeOutcome::Failed {
                reason: git_failure(GitStep::Apply, err),
            };
        }
    }
    match apply(git, vault, &listing, &rejected, today, verify) {
        Ok(Some(outcome)) => outcome,
        Ok(None) => FinalizeOutcome::Merged {
            branch: listing.branch.clone(),
            rejected: rejected.iter().map(|p| p.slug.clone()).collect(),
        },
        Err(Failure(detail)) => FinalizeOutcome::Failed {
            reason: git_failure(GitStep::Apply, detail),
        },
    }
}

/// 사람이 남기는 커밋의 머리 — 앱 편집·자동 저장·채팅 답 되돌리기(`doki-vault` · `doki-ingest` · `doki-note`).
/// 그쪽 머리를 바꾸면 여기도 바꾼다 — 안 맞으면 직접 고친 페이지를 거절로 지운다
const BY_HAND: [&str; 3] = ["edit: ", "save: ", "undo: "];

/// 승인을 기다리는 사이 사람이 고친 페이지(slug) — 거절은 기본 줄기 판으로 되돌리거나 지우므로 AI 가 쓴 것과 함께
/// 사람이 고친 것까지 사라진다. 그런 페이지는 거절하지 않고 막는다(저장 안 한 변경도 같다)
fn edited_by_hand(
    git: &Git,
    vault: &Path,
    default_branch: &str,
    pages: &[&ReviewPage],
) -> Result<Vec<String>, GitError> {
    let range = format!("{default_branch}..HEAD");
    let mut edited = Vec::new();
    for page in pages {
        let path = page.path.as_str();
        let dirty = !git
            .run(
                vault,
                &["--literal-pathspecs", "status", "--porcelain", "--", path],
            )?
            .trim()
            .is_empty();
        let committed = || -> Result<bool, GitError> {
            let subjects = git.run(
                vault,
                &[
                    "--literal-pathspecs",
                    "log",
                    "--format=%s",
                    &range,
                    "--",
                    path,
                ],
            )?;
            Ok(subjects
                .lines()
                .any(|s| BY_HAND.iter().any(|head| s.starts_with(head))))
        };
        if dirty || committed()? {
            edited.push(page.slug.clone());
        }
    }
    Ok(edited)
}

/// 정리 → 볼륨 줄 → 검증 → 병합. 검증이 막으면 그 결과를 돌려주고, 병합까지 가면 None
fn apply(
    git: &Git,
    vault: &Path,
    listing: &crate::ReviewListing,
    rejected: &[&ReviewPage],
    today: &str,
    verify: impl FnOnce(&Git, &Path, &str) -> VerifyOutcome,
) -> Result<Option<FinalizeOutcome>, Failure> {
    let default_branch = listing.default_branch.as_str();
    if !rejected.is_empty() {
        for page in rejected {
            match page.status {
                crate::PageStatus::Added => git.run(
                    vault,
                    &["--literal-pathspecs", "rm", "-q", "--", &page.path],
                )?,
                crate::PageStatus::Modified => git.run(
                    vault,
                    &[
                        "--literal-pathspecs",
                        "checkout",
                        default_branch,
                        "--",
                        &page.path,
                    ],
                )?,
            };
        }
        remove_link_lines(git, vault, default_branch, rejected)?;
        drop_emptied_new_topics(git, vault, default_branch)?;
        if let Some(run_log) = run_log_of(vault, &listing.others)? {
            note_rejections(vault, &run_log, rejected)?;
        }
        git.run(vault, &["add", "-A", "--", "wiki", "outputs"])?;
        let message = format!("chore: reject {} wiki page(s)", rejected.len());
        commit(git, vault, &["commit", "-q", "-m", &message])?;
    }

    refresh_volume_line(git, vault, today)?;

    let base = git
        .run(vault, &["merge-base", "HEAD", default_branch])?
        .trim()
        .to_string();
    match verify(git, vault, &base) {
        VerifyOutcome::Pass => {}
        VerifyOutcome::Fail { defects } => {
            return Ok(Some(FinalizeOutcome::VerifyFailed { defects }));
        }
        VerifyOutcome::Unavailable { expected } => {
            return Ok(Some(FinalizeOutcome::Failed {
                reason: ReviewFailure::VerifyUnavailable { expected },
            }));
        }
    }

    // 승인을 기다리는 사이 앱 밖(Obsidian)에서 고친 문서 — 그대로 두면 기본 줄기로 옮기지 못해 확정이 영영 막힌다.
    // 검증은 작업 폴더 그대로를 봤으므로 이 편집도 거쳤다(원본 raw/ 를 고쳤으면 검증이 막는다). 작업 브랜치에 저장해 함께 병합한다
    save_edits(git, vault)?;
    git.run(vault, &["checkout", "-q", default_branch])?;
    let message = format!("merge: {}", listing.branch);
    if let Err(err) = commit(
        git,
        vault,
        &["merge", "--no-ff", "-q", "-m", &message, &listing.branch],
    ) {
        // 충돌로 멈춘 병합을 반쯤 남기지 않는다 — 기본 브랜치는 병합 전 그대로, 작업 브랜치로 돌아가 승인 대기로 둔다
        let mut detail = err.to_string();
        for step in [
            vec!["merge", "--abort"],
            vec!["checkout", "-q", listing.branch.as_str()],
        ] {
            if let Err(undo) = git.run(vault, &step) {
                detail.push_str(&format!("\n{}: {undo}", step.join(" ")));
            }
        }
        return Err(Failure(detail));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PageStatus;

    fn page(slug: &str) -> ReviewPage {
        ReviewPage {
            path: format!("wiki/{slug}.md"),
            slug: slug.into(),
            status: PageStatus::Added,
        }
    }

    fn noted(text: &str) -> String {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("log.md"), text).unwrap();
        let (a, b) = (page("a"), page("b"));
        note_rejections(dir.path(), "log.md", &[&a, &b]).unwrap();
        fs::read_to_string(dir.path().join("log.md")).unwrap()
    }

    #[test]
    fn rejections_go_at_the_end_of_the_dropped_section() {
        // ui-hangul-ignore: 볼트 run-log 본문
        assert_eq!(
            noted("# Ingest\n\n## Dropped / Issues\n\n- old\n\n## Next\n\nbody\n"),
            "# Ingest\n\n## Dropped / Issues\n\n- old\n- 거절됨: a\n- 거절됨: b\n\n## Next\n\nbody\n"
        );
        assert_eq!(
            noted("# Ingest\n\n## Dropped / Issues\n\n- old\n"),
            "# Ingest\n\n## Dropped / Issues\n\n- old\n- 거절됨: a\n- 거절됨: b\n"
        );
    }

    #[test]
    fn a_missing_dropped_section_is_created() {
        assert_eq!(
            noted("# Ingest\n\nbody\n\n"),
            "# Ingest\n\nbody\n\n## Dropped / Issues\n\n- 거절됨: a\n- 거절됨: b\n"
        );
    }
}
