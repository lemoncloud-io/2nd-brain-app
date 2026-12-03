//! Clippings → raw 이동 때 파일명 정규화 — docs/raw-layout.md § 파일명 정규화(Electron 판 `raw-name.ts`).
//! 이동은 내용 무수정, 이름만 바꾼다. ui-hangul-ignore: 개발자 주석

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::UnicodeNormalization;

const EXT: &str = ".md";
/// `.md` 포함 바이트 상한
const MAX_BYTES: usize = 120;

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

static FORBIDDEN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"[<>:"/\\|?*\x00-\x1F]"#).expect("forbidden pattern"));
// ZWJ·VS16·키캡 연결 시퀀스째 지운다
static EMOJI_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[\p{Extended_Pictographic}\x{FE0F}\x{200D}\x{20E3}]").expect("emoji pattern")
});
static SPACES_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("space pattern"));
static TRAILING_DOTS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[.]+$").expect("dots pattern"));

fn smart(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\u{2019}' | '\u{2018}' | '\u{201C}' | '\u{201D}' => "'".to_string(),
            '\u{2014}' | '\u{2013}' => "-".to_string(),
            '\u{2026}' => "...".to_string(),
            c => c.to_string(),
        })
        .collect()
}

fn truncate_words(stem: &str) -> String {
    let mut kept = stem.to_string();
    while kept.len() + EXT.len() > MAX_BYTES {
        match kept.rfind(' ') {
            // 한 단어가 상한을 넘기면 바이트로 자른다 — 그래도 이름은 남는다(잘린 글자는 대체 문자)
            None | Some(0) => {
                let full = format!("{kept}{EXT}");
                kept =
                    String::from_utf8_lossy(&full.as_bytes()[..MAX_BYTES - EXT.len()]).into_owned();
                break;
            }
            Some(cut) => kept.truncate(cut),
        }
    }
    kept
}

/// 충돌 없는 정규화 이름 — `taken` 은 raw/ 에 이미 있는 이름들(소문자)
pub fn normalize_raw_name(original: &str, taken: &HashSet<String>) -> String {
    let base = original.strip_suffix(EXT).unwrap_or(original);
    let stem = smart(base);
    let stem = FORBIDDEN_RE.replace_all(&stem, "");
    let stem = EMOJI_RE.replace_all(&stem, "");
    let stem = SPACES_RE.replace_all(&stem, " ");
    let stem = TRAILING_DOTS_RE.replace(stem.trim(), "").into_owned();
    let mut stem = if stem.is_empty() {
        "note".to_string()
    } else {
        stem
    };
    if RESERVED.contains(&stem.to_uppercase().as_str()) {
        stem = format!("{stem}-note");
    }
    let stem = truncate_words(&stem);
    let mut name = format!("{stem}{EXT}");
    let mut n = 1;
    while taken.contains(&name.to_lowercase()) {
        let suffixed = format!("{stem}-{n}");
        name = if suffixed.len() + EXT.len() > MAX_BYTES {
            format!("{}{EXT}", truncate_words(&suffixed))
        } else {
            format!("{suffixed}{EXT}")
        };
        n += 1;
    }
    name.nfc().collect()
}
