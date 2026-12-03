//! 병합 전 마지막 결정론 검증 — vault-kit `vault_verify.py`·`vault_volume.py` 의 이식(Electron 판
//! `src/main/verify/vault-verify.ts`·`vault-volume.ts`). 메모리 크기·마커, 레인 흔적, raw/archive append-only,
//! 속성 블록 구조, next_action 모양, 볼륨 줄. 결함 문구는 원본과 같은 영어다(화면이 고칠 방법을 붙인다).
//! 판정이 원본과 같다는 근거는 `tests/vault_kit_parity.rs` 가 같은 볼트에 python3 원본과 나란히 돌려 대조한다.
//! ui-hangul-ignore: 개발자 주석

mod frontmatter;
mod volume;

use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use doki_git::{Git, GitError};
use regex::Regex;
use serde::Serialize;
use specta::Type;

pub use frontmatter::{scan_frontmatter, scan_next_action};
pub use volume::{
    MEMORY_REL, Volume, check_volume, compute_volume, format_volume_line, split_lines,
    write_volume_line,
};

const MEMORY_MAX_BYTES: u64 = 8192;
const MARKER_MAX_BYTES: usize = 200;
const APPEND_ONLY_DIRS: [&str; 2] = ["raw", "archive"];
/// 보관함 루트에 있어야 하는 폴더 — 없으면 검증 불가(원본 exit 2)
pub const EXPECTED_DIRS: [&str; 4] = ["wiki", "raw", "Clippings", "templates"];
const FRONTMATTER_SKIP_DIRS: [&str; 2] = ["raw/", "archive/"];

static MARKER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^- (Last [^:]+):").expect("marker pattern"));
static LANE_KIND_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^kind:\s*ingest\s*$").expect("lane kind pattern"));

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case", tag = "status")]
pub enum VerifyOutcome {
    Pass,
    Fail {
        defects: Vec<String>,
    },
    /// 보관함 루트가 아니다 — 있어야 하는 폴더(문구는 화면이 사전으로)
    Unavailable {
        expected: Vec<String>,
    },
}

/// `Ingest` = 병합 전 검증(실행 기록이 있어야 한다), `None` = 점검 탭 구조 점검
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyLane {
    Ingest,
    None,
}

impl VerifyLane {
    fn name(self) -> &'static str {
        match self {
            Self::Ingest => "ingest",
            Self::None => "none",
        }
    }
}

/// git 이 실패했을 때 원본이 적는 한 줄 — stderr 첫 줄, 없으면 `fallback`. 띄우지 못했으면 그 이유
fn git_failure(err: &GitError, fallback: &str) -> String {
    match err {
        GitError::Failed { stderr, .. } => split_lines(stderr.trim())
            .first()
            .map_or_else(|| fallback.to_string(), |l| (*l).to_string()),
        other => other.to_string(),
    }
}

fn is_vault_root(vault: &Path) -> bool {
    vault.join("VAULT_RULES.md").exists() && EXPECTED_DIRS.iter().all(|d| vault.join(d).is_dir())
}

fn check_memory(vault: &Path, defects: &mut Vec<String>) {
    let memory = vault.join(MEMORY_REL);
    let Ok(meta) = fs::metadata(&memory).map(|m| (m.is_file(), m.len())) else {
        defects.push(format!("{MEMORY_REL} is missing"));
        return;
    };
    if !meta.0 {
        defects.push(format!("{MEMORY_REL} is missing"));
        return;
    }
    if meta.1 >= MEMORY_MAX_BYTES {
        defects.push(format!(
            "{MEMORY_REL} is {} bytes (must stay under {MEMORY_MAX_BYTES})",
            meta.1
        ));
    }
    let text = String::from_utf8_lossy(&fs::read(&memory).unwrap_or_default()).into_owned();
    // 이름순(파이썬 sorted — 코드 포인트 순)으로 중복을 알린다
    let mut counts: std::collections::BTreeMap<String, u32> = std::collections::BTreeMap::new();
    for (index, line) in split_lines(&text).iter().enumerate() {
        let Some(caps) = MARKER_RE.captures(line) else {
            continue;
        };
        let name = caps[1].to_string();
        *counts.entry(name.clone()).or_default() += 1;
        if line.len() > MARKER_MAX_BYTES {
            defects.push(format!(
                "{MEMORY_REL}:{} `- {name}:` line is {} bytes (max {MARKER_MAX_BYTES}); detail belongs in the run-log note",
                index + 1,
                line.len()
            ));
        }
    }
    for (name, count) in counts {
        if count > 1 {
            defects.push(format!(
                "{MEMORY_REL} has {count} `- {name}:` lines; the line is replaced, never appended"
            ));
        }
    }
}

/// base 대비 추가·수정 경로 + 아직 안 올린 파일(커밋 전에 검증하는 레인도 있다)
fn changed_outputs(git: &Git, vault: &Path, base: &str) -> Option<Vec<String>> {
    let diff = git
        .run(
            vault,
            &[
                "diff",
                "--name-status",
                "--end-of-options",
                base,
                "--",
                "outputs",
            ],
        )
        .ok()?;
    let untracked = git
        .run(
            vault,
            &[
                "ls-files",
                "--others",
                "--exclude-standard",
                "--",
                "outputs",
            ],
        )
        .ok()?;
    let mut paths = Vec::new();
    for line in split_lines(&diff) {
        let (status, rest) = line.split_once('\t').unwrap_or((line, ""));
        if status.starts_with(['A', 'M', 'R']) {
            paths.push(rest.rsplit('\t').next().unwrap_or(rest).to_string());
        }
    }
    paths.extend(
        split_lines(&untracked)
            .into_iter()
            .filter(|p| !p.trim().is_empty())
            .map(str::to_string),
    );
    Some(paths)
}

fn check_lane_trace(
    git: &Git,
    vault: &Path,
    base: &str,
    lane: VerifyLane,
    defects: &mut Vec<String>,
) {
    if lane == VerifyLane::None {
        return;
    }
    let Some(paths) = changed_outputs(git, vault, base) else {
        defects.push(format!(
            "lane trace check could not run for {} (git diff against {base} failed)",
            lane.name()
        ));
        return;
    };
    for rel in paths {
        if !(rel.starts_with("outputs/runs/") && rel.ends_with(".md")) {
            continue;
        }
        let Ok(text) = fs::read(vault.join(&rel)).map(String::from_utf8) else {
            continue;
        };
        let Ok(text) = text else {
            continue;
        };
        let head: String = text.chars().take(2000).collect();
        if LANE_KIND_RE.is_match(&head) {
            return;
        }
    }
    defects.push(format!(
        "no outputs/runs/ run-log with `kind: ingest` added or modified against {base} after a {} run",
        lane.name()
    ));
}

fn check_append_only(git: &Git, vault: &Path, base: &str, defects: &mut Vec<String>) {
    let existing: Vec<&str> = APPEND_ONLY_DIRS
        .iter()
        .copied()
        .filter(|d| vault.join(d).exists())
        .collect();
    if existing.is_empty() {
        return;
    }
    // base 가 `-` 로 시작해도 옵션으로 읽히지 않게(pub API — 지금 호출자는 기본 브랜치 이름만 넘긴다)
    let mut args = vec!["diff", "--name-status", "--end-of-options", base, "--"];
    args.extend(&existing);
    let diff = match git.run(vault, &args) {
        Ok(out) => out,
        Err(err) => {
            defects.push(format!(
                "append-only check could not run: {}",
                git_failure(&err, "git diff failed")
            ));
            return;
        }
    };
    for line in split_lines(&diff) {
        if line.trim().is_empty() {
            continue;
        }
        let (status, rest) = line.split_once('\t').unwrap_or((line, ""));
        // 새 스냅샷만 허용된다
        if status.starts_with('A') {
            continue;
        }
        defects.push(format!(
            "append-only violation ({status}): {}",
            rest.replace('\t', " -> ")
        ));
    }
}

fn check_frontmatter(git: &Git, vault: &Path, defects: &mut Vec<String>) {
    let listed = match git.run(vault, &["ls-files", "-z", "*.md"]) {
        Ok(out) => out,
        Err(err) => {
            defects.push(format!(
                "frontmatter check could not run: {}",
                git_failure(&err, "git ls-files failed")
            ));
            return;
        }
    };
    for rel in listed.split('\0') {
        if rel.is_empty() || FRONTMATTER_SKIP_DIRS.iter().any(|d| rel.starts_with(d)) {
            continue;
        }
        let path = vault.join(rel);
        // 스테이징된 삭제
        if !path.is_file() {
            continue;
        }
        let text = match fs::read(&path).map(String::from_utf8) {
            Ok(Ok(text)) => text,
            Ok(Err(err)) => {
                defects.push(format!(
                    "{rel}: could not read for the frontmatter check ({err})"
                ));
                continue;
            }
            Err(err) => {
                defects.push(format!(
                    "{rel}: could not read for the frontmatter check ({err})"
                ));
                continue;
            }
        };
        // 원본 read_text 처럼 줄 끝을 \n 하나로 — Windows 에서 쓴 CRLF 페이지도 같은 판정
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let structural = scan_frontmatter(&text, rel);
        let clean = structural.is_empty();
        defects.extend(structural);
        // 읽히지 않는 블록에서는 next_action 판정이 뜻이 없다
        if clean {
            defects.extend(scan_next_action(&text, rel));
        }
    }
}

/// 원본 main() 과 같은 순서로 점검한다. 보관함 루트가 아니면 검증 불가
pub fn verify_vault(git: &Git, vault: &Path, base: &str, lane: VerifyLane) -> VerifyOutcome {
    if !is_vault_root(vault) {
        return VerifyOutcome::Unavailable {
            expected: EXPECTED_DIRS.iter().map(|d| (*d).to_string()).collect(),
        };
    }
    let base = if base.trim().is_empty() {
        "HEAD"
    } else {
        base.trim()
    };
    let mut defects = Vec::new();
    check_memory(vault, &mut defects);
    check_lane_trace(git, vault, base, lane, &mut defects);
    check_append_only(git, vault, base, &mut defects);
    check_frontmatter(git, vault, &mut defects);
    defects.extend(check_volume(vault));
    if defects.is_empty() {
        VerifyOutcome::Pass
    } else {
        VerifyOutcome::Fail { defects }
    }
}
