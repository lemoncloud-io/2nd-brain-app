//! 볼륨 줄 — VAULT_MEMORY `- Volume to date:` 줄을 실행 기록의 fold 로 다시 계산한다(원본 `vault_volume.py`,
//! Electron 판 `vault-volume.ts`). ui-hangul-ignore: 개발자 주석 · 볼륨 줄 형식(볼트 데이터, 원본과 같은 글자)

use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;

pub const MEMORY_REL: &str = "wiki/VAULT_MEMORY.md";
const RUNS_DIR_REL: &str = "outputs/runs";
const TOPICS_DIR_REL: &str = "wiki/topics";
const LEDGER_REL: &str = "docs/vault-ingest-log.md";
const NO_DATE: &str = "—";
const WIKI_NON_NOTES: [&str; 3] = ["INDEX.md", "VAULT_MEMORY.md", "TOPIC_MAP.md"];

static LEDGER_BULLET_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^- Last Ingest:\s*(\d{4}-\d{2}-\d{2})").expect("ledger pattern")
});
static LEDGER_PROCESSED_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"processed\s+(\d+)\s+clipping").expect("processed pattern"));
static KIND_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^kind:\s*(\S+)").expect("kind pattern"));
static PROCESSED_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^processed:\s*(\d+)").expect("processed pattern"));
static RUN_DATE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?m)^run_date:\s*"?([0-9-]{10})"#).expect("run date pattern"));
static UP_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^up:\s*(.*)$").expect("up pattern"));
static VOLUME_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^- Volume to date: (\d+) ingest runs / (\d+) clippings \((\S+) → (\S+)\) → wiki (\d+) notes.*토픽 (\d+) root \+ (\d+) sub",
    )
    .expect("volume pattern")
});

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    pub runs: u64,
    pub clippings: u64,
    pub first: String,
    pub last: String,
    pub notes: u64,
    pub root: u64,
    pub sub: u64,
}

/// 파이썬 `str.splitlines` — 줄 끝 문자 집합이 같고 마지막 빈 줄을 만들지 않는다
pub fn split_lines(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let end_len = match c {
            '\r' if chars.peek().is_some_and(|(_, n)| *n == '\n') => {
                chars.next();
                2
            }
            '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{1c}' | '\u{1d}' | '\u{1e}' | '\u{85}'
            | '\u{2028}' | '\u{2029}' => c.len_utf8(),
            _ => continue,
        };
        out.push(&text[start..i]);
        start = i + end_len;
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

fn read_lossy(path: &Path) -> String {
    String::from_utf8_lossy(&fs::read(path).unwrap_or_default()).into_owned()
}

/// pathlib `glob("*.md")` — 셸과 달리 점으로 시작하는 이름(`._x.md` 등)도 잡는다. 이름순(코드 포인트)
fn md_entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".md"))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// 원본은 `text.split("---", 2)[1]` — 첫 `---` 뒤부터 다음 `---` 앞까지
fn frontmatter(text: &str) -> &str {
    if !text.starts_with("---") {
        return "";
    }
    text[3..]
        .find("---")
        .map_or("", |close| &text[3..3 + close])
}

type Fold = (u64, u64, Option<String>, Option<String>);

fn min_max(mut dates: Vec<String>) -> (Option<String>, Option<String>) {
    dates.sort();
    (dates.first().cloned(), dates.last().cloned())
}

fn fold_ledger(vault: &Path) -> Fold {
    let ledger = vault.join(LEDGER_REL);
    if !ledger.is_file() {
        return (0, 0, None, None);
    }
    let text = read_lossy(&ledger);
    let mut dates = Vec::new();
    let mut clippings = 0;
    for caps in LEDGER_BULLET_RE.captures_iter(&text) {
        let whole = caps.get(0).expect("match");
        dates.push(caps[1].to_string());
        let rest = &text[whole.end()..];
        let line = rest.split('\n').next().unwrap_or("");
        if let Some(p) = LEDGER_PROCESSED_RE.captures(line) {
            clippings += p[1].parse::<u64>().unwrap_or(0);
        }
    }
    if dates.is_empty() {
        return (0, 0, None, None);
    }
    let runs = dates.len() as u64;
    let (first, last) = min_max(dates);
    (runs, clippings, first, last)
}

fn fold_runlogs(vault: &Path) -> Fold {
    let dir = vault.join(RUNS_DIR_REL);
    if !dir.is_dir() {
        return (0, 0, None, None);
    }
    let (mut runs, mut clippings, mut dates) = (0, 0, Vec::new());
    for name in md_entries(&dir) {
        let text = read_lossy(&dir.join(&name));
        let fm = frontmatter(&text);
        if KIND_RE.captures(fm).is_none_or(|k| &k[1] != "ingest") {
            continue;
        }
        runs += 1;
        if let Some(p) = PROCESSED_RE.captures(fm) {
            clippings += p[1].parse::<u64>().unwrap_or(0);
        }
        if let Some(d) = RUN_DATE_RE.captures(fm) {
            dates.push(d[1].to_string());
        }
    }
    let (first, last) = min_max(dates);
    (runs, clippings, first, last)
}

fn count_wiki_notes(vault: &Path) -> u64 {
    let dir = vault.join("wiki");
    if !dir.is_dir() {
        return 0;
    }
    md_entries(&dir)
        .iter()
        .filter(|n| !WIKI_NON_NOTES.contains(&n.as_str()))
        .count() as u64
}

fn count_topics(vault: &Path) -> (u64, u64) {
    let dir = vault.join(TOPICS_DIR_REL);
    if !dir.is_dir() {
        return (0, 0);
    }
    let (mut root, mut sub) = (0, 0);
    for name in md_entries(&dir) {
        let text = read_lossy(&dir.join(&name));
        // 원본 정규식 그대로 — `up:` 값이 비면 \s* 가 줄바꿈을 넘어 다음 줄을 값으로 읽는다
        let up = UP_RE
            .captures(frontmatter(&text))
            .map(|c| c[1].trim().trim_matches('"').to_string());
        if up.is_some_and(|v| !v.is_empty()) {
            sub += 1;
        } else {
            root += 1;
        }
    }
    (root, sub)
}

pub fn compute_volume(vault: &Path) -> Volume {
    let (led_runs, led_clips, led_first, led_last) = fold_ledger(vault);
    let (log_runs, log_clips, log_first, log_last) = fold_runlogs(vault);
    let (root, sub) = count_topics(vault);
    Volume {
        runs: led_runs + log_runs,
        clippings: led_clips + log_clips,
        first: led_first
            .or(log_first)
            .unwrap_or_else(|| NO_DATE.to_string()),
        last: log_last.or(led_last).unwrap_or_else(|| NO_DATE.to_string()),
        notes: count_wiki_notes(vault),
        root,
        sub,
    }
}

pub fn format_volume_line(vol: &Volume, asof: &str) -> String {
    format!(
        "- Volume to date: {} ingest runs / {} clippings ({} → {}) → wiki {} notes(실측 {asof}), 토픽 {} root + {} sub — fold 파생값, 수동 편집 금지 (vault_volume.py --write)",
        vol.runs, vol.clippings, vol.first, vol.last, vol.notes, vol.root, vol.sub
    )
}

fn stored_line(vault: &Path) -> Option<(usize, String)> {
    let memory = vault.join(MEMORY_REL);
    if !memory.is_file() {
        return None;
    }
    let text = read_lossy(&memory);
    split_lines(&text)
        .iter()
        .position(|l| l.starts_with("- Volume to date:"))
        .map(|i| (i + 1, split_lines(&text)[i].to_string()))
}

/// 저장된 볼륨 줄이 fold 와 다르면 결함 문구. 줄이 없으면 빈 목록
pub fn check_volume(vault: &Path) -> Vec<String> {
    let Some((lineno, line)) = stored_line(vault) else {
        return Vec::new();
    };
    let vol = compute_volume(vault);
    let Some(caps) = VOLUME_RE.captures(&line) else {
        return vec![format!(
            "{MEMORY_REL}:{lineno} Volume line does not parse; expected: {}",
            format_volume_line(&vol, "<date>")
        )];
    };
    let num = |i: usize| caps[i].parse::<u64>().ok();
    let fields: [(&str, String, String); 7] = [
        ("runs", caps[1].to_string(), vol.runs.to_string()),
        ("clippings", caps[2].to_string(), vol.clippings.to_string()),
        ("first", caps[3].to_string(), vol.first.clone()),
        ("last", caps[4].to_string(), vol.last.clone()),
        ("notes", caps[5].to_string(), vol.notes.to_string()),
        ("root", caps[6].to_string(), vol.root.to_string()),
        ("sub", caps[7].to_string(), vol.sub.to_string()),
    ];
    // 숫자 칸은 숫자로 비교한다(`007` 과 7 은 같다)
    let differs = |i: usize, got: &str, want: &str| -> bool {
        if matches!(i, 2 | 3) {
            got != want
        } else {
            num(i + 1).map(|n| n.to_string()).as_deref() != Some(want)
        }
    };
    let diffs: Vec<String> = fields
        .iter()
        .enumerate()
        .filter(|(i, (_, got, want))| differs(*i, got, want))
        .map(|(i, (key, got, want))| {
            let shown = if matches!(i, 2 | 3) {
                got.clone()
            } else {
                num(i + 1).map_or_else(|| got.clone(), |n| n.to_string())
            };
            format!("{key}={shown} (ledger fold: {want})")
        })
        .collect();
    if diffs.is_empty() {
        return Vec::new();
    }
    vec![format!(
        "{MEMORY_REL}:{lineno} Volume line drifted from the ledger fold — {}; run vault_volume.py --write",
        diffs.join(", ")
    )]
}

/// `--write` — 저장된 줄이 있을 때만 제자리에서 바꾼다. 없으면 아무것도 쓰지 않는다
pub fn write_volume_line(vault: &Path, today: &str) -> std::io::Result<()> {
    let memory = vault.join(MEMORY_REL);
    if !memory.is_file() {
        return Ok(());
    }
    let text = read_lossy(&memory);
    let mut lines: Vec<String> = split_lines(&text).into_iter().map(str::to_string).collect();
    let Some(index) = lines
        .iter()
        .position(|l| l.starts_with("- Volume to date:"))
    else {
        return Ok(());
    };
    lines[index] = format_volume_line(&compute_volume(vault), today);
    fs::write(&memory, format!("{}\n", lines.join("\n")))
}
