//! 문서 하나의 "바뀐 곳"(Electron 판 `doc-changes.ts`) — 기준 시점 이후 바뀐 줄 범위와 지운 글. 줄 비교는 git 이 한다:
//! 추적 파일은 기준 커밋과, 비추적 노트는 실행 전 사본과 견준다. 기준은 "그 시각 이전 마지막 기록"이다 — 없으면 그 기준을 끄고
//! 이유를 말한다. 못 읽은 것은 절대 "바뀐 곳이 없다"로 내보내지 않는다. ui-hangul-ignore: 개발자 주석

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use doki_git::{Git, GitError, SpawnOpts};
use doki_vault::{is_vault_file, resolve_in_vault, sha256_hex};
use regex::Regex;

use crate::store::{RecordRead, RunRecord, RunState, RunStore};
use crate::types::{
    AddedLines, ChangeKind, ChangeSince, ChangesUnavailable, DocChanges, RemovedText,
};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// 로컬 diff 는 금방 끝난다 — 멈춘 git 을 오래 기다리지 않는다
const DIFF_TIMEOUT: Duration = Duration::from_secs(30);
const DIFF_CAP: usize = 512 * 1024;

static HUNK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@").expect("hunk header"));

/// `git diff -U0` 의 hunk 헤더를 줄 범위로 — `@@ -a,b +c,d @@` 의 c·d 는 바뀐 뒤 파일의 줄이다.
/// d 가 0 이면 지우기만 한 자리라 c 가 그 앞 줄이다
pub fn parse_diff(out: &str) -> (Vec<AddedLines>, Vec<RemovedText>) {
    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut after = 0u32;
    let mut pending: Vec<String> = Vec::new();
    let mut in_hunk = false;
    let flush = |pending: &mut Vec<String>, removed: &mut Vec<RemovedText>, after: u32| {
        if !pending.is_empty() {
            removed.push(RemovedText {
                after,
                text: pending.join("\n"),
            });
            pending.clear();
        }
    };
    for line in out.split('\n') {
        if let Some(hunk) = HUNK.captures(line) {
            flush(&mut pending, &mut removed, after);
            in_hunk = true;
            let from: u32 = hunk[1].parse().unwrap_or(0);
            let count: u32 = hunk.get(2).map_or(1, |c| c.as_str().parse().unwrap_or(0));
            if count > 0 {
                added.push(AddedLines {
                    from,
                    to: from + count - 1,
                });
            }
            after = if count > 0 {
                from.saturating_sub(1)
            } else {
                from
            };
            continue;
        }
        // 파일 머리글(`--- a/x`)은 hunk 밖이라 지운 줄로 세지 않는다. CRLF 보관함의 `\r` 은 화면에 남기지 않는다
        if in_hunk && let Some(text) = line.strip_prefix('-') {
            pending.push(text.strip_suffix('\r').unwrap_or(text).to_string());
        }
    }
    flush(&mut pending, &mut removed, after);
    (added, removed)
}

/// 기준을 찾은 결과 — 못 찾은 것과 못 읽은 것을 가른다
enum Base<T> {
    At(T),
    Missing,
    Failed,
}

/// 비추적 노트의 기준 — 실행 전 사본, 아니면 그 사이에 생긴 파일
enum Copy {
    File(PathBuf),
    New,
}

fn unavailable(reason: ChangesUnavailable) -> DocChanges {
    DocChanges::Unavailable { reason }
}

/// 이 컴퓨터 시간대의 그날 0시(epoch ms)
fn start_of_day(ms: i64) -> i64 {
    let Ok(at) = jiff::Timestamp::from_millisecond(ms) else {
        return ms;
    };
    at.to_zoned(jiff::tz::TimeZone::system())
        .start_of_day()
        .map_or(ms, |z| z.timestamp().as_millisecond())
}

fn changed_in(record: &RunRecord, rel: &str) -> Option<ChangeKind> {
    record
        .changes
        .as_ref()?
        .files
        .iter()
        .find(|f| f.rel == rel)
        .map(|f| f.kind)
}

/// 없는 파일과 못 읽은 파일을 가른다 — 권한·입출력 실패를 "없다" 로 말하지 않게
fn is_file(full: &Path) -> bool {
    match fs::metadata(full) {
        Ok(meta) => meta.is_file(),
        Err(err) => {
            if err.kind() != std::io::ErrorKind::NotFound {
                eprintln!(
                    "[doki] could not check the base copy {}: {err}",
                    full.display()
                );
            }
            false
        }
    }
}

fn hash_of(full: &Path) -> Option<String> {
    fs::read(full)
        .ok()
        .map(|d| sha256_hex(&String::from_utf8_lossy(&d)))
}

fn diff(
    git: &Git,
    vault: &Path,
    full: &Path,
    args: &[&str],
    hash: &str,
    no_index: bool,
) -> DocChanges {
    // `--no-index` 는 차이가 있으면 1 로 끝난다 — 오류가 아니다. 다른 갈래에서 1 은 실패다
    let opts = SpawnOpts {
        timeout: DIFF_TIMEOUT,
        ok_codes: if no_index { vec![0, 1] } else { vec![0] },
        cap: DIFF_CAP,
    };
    let run = match git.spawn(vault, args, &opts) {
        Ok(run) => run,
        Err(err) => {
            eprintln!("[doki] could not diff the changes: {}", err.stderr);
            return unavailable(ChangesUnavailable::Failed);
        }
    };
    if run.truncated {
        return unavailable(ChangesUnavailable::TooBig);
    }
    // `--no-index` 의 1 은 "다르다" 이자 "열지 못했다" 다 — 차이를 못 읽었으면 없다고 하지 않는다
    if run.code == 1 && !run.stdout.contains("@@") {
        eprintln!("[doki] read the changes but the diff is empty");
        return unavailable(ChangesUnavailable::Failed);
    }
    // 견주는 사이에 저장이 끼면 줄 번호는 새 내용, 해시는 옛 내용이 된다 — 그 짝은 내보내지 않는다
    if hash_of(full).as_deref() != Some(hash) {
        return unavailable(ChangesUnavailable::ChangedMidway);
    }
    let (added, removed) = parse_diff(&run.stdout);
    DocChanges::Ready {
        added,
        removed,
        hash: hash.to_string(),
    }
}

/// 그 시각 이전 마지막 커밋
fn commit_before(git: &Git, vault: &Path, cutoff: i64) -> Base<String> {
    let at =
        jiff::Timestamp::from_millisecond(cutoff).map_or_else(|_| String::new(), |t| t.to_string());
    match git.run(
        vault,
        &["rev-list", "-1", &format!("--before={at}"), "HEAD"],
    ) {
        Ok(out) if out.trim().is_empty() => Base::Missing,
        Ok(out) => Base::At(out.trim().to_string()),
        // 커밋이 하나도 없는 보관함은 HEAD 가 없어 실패한다 — 그것만 "기록 없음"
        Err(err) => {
            if git
                .run(vault, &["rev-parse", "--verify", "--quiet", "HEAD"])
                .is_err()
            {
                return Base::Missing;
            }
            eprintln!("[doki] could not find the base commit: {err}");
            Base::Failed
        }
    }
}

fn has_commit(git: &Git, vault: &Path, commit: &str) -> Base<String> {
    match git.run(vault, &["cat-file", "-e", &format!("{commit}^{{commit}}")]) {
        Ok(_) => Base::At(commit.to_string()),
        Err(GitError::Failed {
            code: Some(1 | 128),
            ..
        }) => Base::Missing,
        Err(err) => {
            eprintln!("[doki] could not check the base commit {commit}: {err}");
            Base::Failed
        }
    }
}

fn snapshot_in(store: &RunStore, vault: &Path, record: &RunRecord, rel: &str) -> Base<Copy> {
    let file = store.snapshot_file(vault, &record.id, rel);
    if is_file(&file) {
        return Base::At(Copy::File(file));
    }
    if changed_in(record, rel) == Some(ChangeKind::Created) {
        Base::At(Copy::New)
    } else {
        Base::Missing
    }
}

fn snapshot_before(store: &RunStore, vault: &Path, rel: &str, cutoff: i64) -> Base<Copy> {
    let (list, failed) = store.read_all(vault);
    // 못 읽은 기록이 하나라도 있으면 그것이 더 가까운 기준이었을 수 있다 — 넘겨짚지 않는다
    if failed > 0 {
        return Base::Failed;
    }
    let mut done: Vec<RunRecord> = list
        .into_iter()
        .filter(|r| r.state == RunState::Done)
        .collect();
    done.sort_by_key(|a| std::cmp::Reverse(a.started_at));
    for record in done.iter().filter(|r| r.started_at <= cutoff) {
        let file = store.snapshot_file(vault, &record.id, rel);
        if is_file(&file) {
            return Base::At(Copy::File(file));
        }
    }
    // 기준 시각 뒤에 처음으로 이 파일을 건드린 실행이 "만들었다"면 그때는 없던 파일이다
    let first = done
        .iter()
        .rev()
        .find(|r| r.started_at > cutoff && changed_in(r, rel).is_some());
    if first.is_some_and(|r| changed_in(r, rel) == Some(ChangeKind::Created)) {
        Base::At(Copy::New)
    } else {
        Base::Missing
    }
}

/// 그 문서의 바뀐 곳 — `now` 는 epoch ms(오늘·어제 기준을 정한다)
pub fn doc_changes(
    git: &Git,
    store: &RunStore,
    vault: &Path,
    rel: &str,
    since: &ChangeSince,
    now: i64,
) -> DocChanges {
    if !is_vault_file(rel) || resolve_in_vault(vault, rel).is_none() {
        return unavailable(ChangesUnavailable::NotFound);
    }
    let full = vault.join(rel);
    let text = match fs::read(&full) {
        Ok(data) => String::from_utf8_lossy(&data).into_owned(),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return unavailable(ChangesUnavailable::NotFound);
        }
        Err(err) => {
            eprintln!("[doki] could not open the document to show changes {rel}: {err}");
            return unavailable(ChangesUnavailable::Failed);
        }
    };
    // 리더가 그리고 있는 내용과 같은 것을 견줬는지 화면이 가린다
    let hash = sha256_hex(&text);
    let record = match since {
        ChangeSince::Change { id } => match store.read_record_or(vault, id) {
            RecordRead::Record(record) => Some(*record),
            RecordRead::Gone => return unavailable(ChangesUnavailable::Gone),
            RecordRead::Failed => return unavailable(ChangesUnavailable::Failed),
        },
        _ => None,
    };
    let cutoff = match since {
        ChangeSince::Yesterday => start_of_day(now) - DAY_MS,
        _ => start_of_day(now),
    };
    // 기준을 못 찾았을 때의 말 — 답 기준이면 기록이 지워진 것이고, 날짜 기준이면 그때 기록이 없는 것이다
    let missing = || {
        unavailable(match since {
            ChangeSince::Change { .. } => ChangesUnavailable::Gone,
            ChangeSince::Today => ChangesUnavailable::NoBaseToday,
            ChangeSince::Yesterday => ChangesUnavailable::NoBaseYesterday,
        })
    };
    let literal = format!(":(literal){rel}");
    let tracked = match git.run(vault, &["ls-files", "-z", "--", &literal]) {
        Ok(out) => !out.is_empty(),
        Err(err) => {
            eprintln!("[doki] could not read whether the file is tracked {rel}: {err}");
            return unavailable(ChangesUnavailable::Failed);
        }
    };
    if tracked {
        let base = match &record {
            Some(record) => has_commit(git, vault, &record.base),
            None => commit_before(git, vault, cutoff),
        };
        return match base {
            Base::Failed => unavailable(ChangesUnavailable::Failed),
            Base::Missing => missing(),
            Base::At(commit) => diff(
                git,
                vault,
                &full,
                &["diff", "--no-color", "-U0", &commit, "--", &literal],
                &hash,
                false,
            ),
        };
    }
    let base = match &record {
        Some(record) => snapshot_in(store, vault, record, rel),
        None => snapshot_before(store, vault, rel, cutoff),
    };
    match base {
        Base::Failed => unavailable(ChangesUnavailable::Failed),
        Base::Missing => missing(),
        // 기준 시점에 없던 파일 — 전부 더한 줄이다
        Base::At(Copy::New) => {
            let lines = if text.is_empty() {
                0
            } else {
                text.strip_suffix('\n').unwrap_or(&text).split('\n').count()
            };
            DocChanges::Ready {
                added: if lines == 0 {
                    Vec::new()
                } else {
                    vec![AddedLines {
                        from: 1,
                        to: u32::try_from(lines).unwrap_or(u32::MAX),
                    }]
                },
                removed: Vec::new(),
                hash,
            }
        }
        Base::At(Copy::File(copy)) => {
            let copy = copy.to_string_lossy().into_owned();
            let full_text = full.to_string_lossy().into_owned();
            diff(
                git,
                vault,
                &full,
                &[
                    "diff",
                    "--no-color",
                    "--no-index",
                    "-U0",
                    "--",
                    &copy,
                    &full_text,
                ],
                &hash,
                true,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hunk_headers_become_added_ranges_and_removed_text() {
        let out = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -2,0 +3,2 @@\n+a\n+b\n@@ -5,2 +6,0 @@\n-old one\r\n-old two\n";
        let (added, removed) = parse_diff(out);
        assert_eq!(added, vec![AddedLines { from: 3, to: 4 }]);
        assert_eq!(
            removed,
            vec![RemovedText {
                after: 6,
                text: "old one\nold two".into()
            }]
        );
    }

    #[test]
    fn a_header_without_a_count_is_one_line_and_file_headers_are_not_removed_lines() {
        let (added, removed) = parse_diff("--- a/x\n+++ b/x\n@@ -1 +1 @@\n-was\n+now\n");
        assert_eq!(added, vec![AddedLines { from: 1, to: 1 }]);
        assert_eq!(
            removed,
            vec![RemovedText {
                after: 0,
                text: "was".into()
            }]
        );
    }
}
