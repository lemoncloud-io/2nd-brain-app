//! 검색 — BM25(k1=1.2, b=0.75) 결정론 구현(Electron 판 `src/shared/wiki/search.ts`). 필드 둘: 제목(+파일 이름, ×3)·본문.
//! 한중일은 띄어쓰기 대신 2글자 쌍으로 걸리게 질의 토큰을 리터럴 부분문자열로 센다. 길이는 JS 와 같은 UTF-16 단위로 잰다
//! (점수가 소수 끝자리까지 같아야 순위가 같다). ui-hangul-ignore: 개발자 주석 · 불용어

use std::sync::LazyLock;

use memchr::memmem::Finder;
use regex::Regex;
use serde::Serialize;
use specta::Type;

use crate::collate::Collator;
use crate::par::par_map;

const K1: f64 = 1.2;
const B: f64 = 0.75;
const TITLE_BOOST: f64 = 3.0;

const STOPWORDS: &[&str] = &[
    "the",
    "a",
    "an",
    "is",
    "are",
    "of",
    "to",
    "and",
    "or",
    "in",
    "on",
    "for",
    "it",
    "그리고",
    "하지만",
    "그러나",
    "저는",
    "저의",
    "입니다",
    "합니다",
    "이것",
    "그것",
];

static SPLIT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}_]+").expect("split pattern"));
static HAS_WORD_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\p{L}\p{N}]").expect("word pattern"));
/// 줄 머리 두 단계(코드 울타리 줄·제목/인용/목록 기호) 사이의 정규식 — 기호·링크만 다루고 줄 경계를 보지 않는다
static LINK_STEPS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    [
        (r"!?\[\[([^\]|]+)\|([^\]]+)\]\]", "${2}"),
        (r"!?\[\[([^\]]+)\]\]", "${1}"),
        (r"!?\[([^\]]*)\]\([^)]*\)", "${1}"),
    ]
    .into_iter()
    .map(|(re, to)| (Regex::new(re).expect("plain text pattern"), to))
    .collect()
});
static MARK_STEPS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    [(r"\*\*|__|[*`|]", ""), (r"[ \t]+", " ")]
        .into_iter()
        .map(|(re, to)| (Regex::new(re).expect("plain text pattern"), to))
        .collect()
});

/// JS `\s` — Rust `char::is_whitespace` 와 달리 U+FEFF 를 넣고 U+0085 를 뺀다
fn js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// JS 줄 끝 — `^`·`$`(m 플래그)와 `.` 이 보는 것. `\r\n` 은 두 줄 끝이라 그 사이에도 줄 머리가 선다
fn js_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// JS `text.replace(/^…/gm, '')` — 줄 머리마다 `matcher` 를 대 보고 맞은 길이만큼 지운다.
/// Rust regex 는 `\r\n` 사이를 줄 머리로 보지 않아(CRLF 모드도) 윈도우 줄바꿈 문서의 스니펫이 갈렸다
fn strip_line_heads(text: &str, matcher: impl Fn(&str) -> Option<usize>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut at = 0;
    while at <= text.len() {
        let head = at == 0 || text[..at].chars().next_back().is_some_and(js_line_end);
        if head && let Some(len) = matcher(&text[at..]).filter(|len| *len > 0) {
            out.push_str(&text[copied..at]);
            at += len;
            copied = at;
            continue;
        }
        match text[at..].chars().next() {
            Some(c) => at += c.len_utf8(),
            None => break,
        }
    }
    out.push_str(&text[copied..]);
    out
}

/// `^\s*(```|~~~).*$` — 앞 공백(줄 바꿈 포함)·울타리·줄 끝까지
fn fence_line(s: &str) -> Option<usize> {
    let rest = s.trim_start_matches(js_space);
    if !(rest.starts_with("```") || rest.starts_with("~~~")) {
        return None;
    }
    let tail = rest[3..].find(js_line_end).unwrap_or(rest.len() - 3);
    Some(s.len() - rest.len() + 3 + tail)
}

/// `^\s{0,3}(#{1,6}|>+|[-*+]|\d+[.)])\s+` — 고정 기호 뒤 공백이 하나 이상이면 그 공백까지
fn block_marker(s: &str) -> Option<usize> {
    let mut at = 0;
    for c in s.chars().take(3) {
        if !js_space(c) {
            break;
        }
        at += c.len_utf8();
    }
    let rest = &s[at..];
    let run = |pred: fn(char) -> bool| rest.find(|c: char| !pred(c)).unwrap_or(rest.len());
    let mark = match rest.chars().next()? {
        '#' => Some(run(|c| c == '#')).filter(|n| *n <= 6)?,
        '>' => run(|c| c == '>'),
        '-' | '*' | '+' => 1,
        c if c.is_ascii_digit() => {
            let digits = run(|c| c.is_ascii_digit());
            matches!(rest[digits..].chars().next(), Some('.' | ')')).then_some(digits + 1)?
        }
        _ => return None,
    };
    let after = &rest[mark..];
    let spaces = after.len() - after.trim_start_matches(js_space).len();
    (spaces > 0).then_some(at + mark + spaces)
}

/// 검색할 문서 하나
#[derive(Debug, Clone, PartialEq)]
pub struct SearchablePage {
    pub rel: String,
    pub slug: String,
    pub title: String,
    pub body: String,
    /// 속성 `tags` 와 본문 `#태그` — `#태그` 검색이 거른다
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct SearchHit {
    pub rel: String,
    pub title: String,
    /// 늘 유한한 값 — specta 가 f64 를 `number | null` 로 내지 않게 number 로 적는다
    #[specta(type = u32)]
    pub score: f64,
    pub snippet: String,
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7AF | 0x4E00..=0x9FFF | 0x3040..=0x30FF)
}

/// 한중일 한 글자 — 거의 모든 본문에 있어 그것만으로는 근거를 가르지 못한다
fn is_cjk_char(token: &str) -> bool {
    let mut chars = token.chars();
    matches!((chars.next(), chars.next()), (Some(c), None) if is_cjk(c))
}

/// 질의 토크나이저 — 소문자, 공백·구두점 분리, 소량 불용어, 한중일 토큰이 2보다 길면 2글자 쌍 + 원 토큰.
/// 한중일 한 글자 토큰은 질의에 다른 말이 있으면 뺀다
pub fn tokenize_query(query: &str) -> Vec<String> {
    let lowered = query.to_lowercase();
    let words: Vec<&str> = SPLIT_RE
        .split(&lowered)
        .filter(|t| !t.is_empty() && !STOPWORDS.contains(t))
        .collect();
    let raw: Vec<&str> = if words.iter().all(|t| is_cjk_char(t)) {
        words
    } else {
        words.into_iter().filter(|t| !is_cjk_char(t)).collect()
    };
    let mut out = Vec::new();
    for token in raw {
        if token.chars().any(is_cjk) && utf16_len(token) > 2 {
            let chars: Vec<char> = token.chars().collect();
            for pair in chars.windows(2) {
                out.push(pair.iter().collect());
            }
            out.push(token.to_string());
        } else {
            out.push(token.to_string());
        }
    }
    out
}

/// 리터럴(정규식 아님) 겹치지 않는 출현 횟수
fn count_literal(haystack: &str, needle: &Finder<'_>) -> u32 {
    if needle.needle().is_empty() {
        return 0;
    }
    u32::try_from(needle.find_iter(haystack.as_bytes()).count()).unwrap_or(u32::MAX)
}

/// BM25 tf 항 — 길이는 글자 수(UTF-16)로 정규화한다(한중일 본문은 단어 경계가 없다)
fn term_weight(tf: u32, length: usize, avg: f64) -> f64 {
    if tf == 0 {
        return 0.0;
    }
    let tf = f64::from(tf);
    #[allow(clippy::cast_precision_loss)] // 문서 길이는 2^53 보다 훨씬 작다
    let length = length as f64;
    let avg = if avg == 0.0 { 1.0 } else { avg };
    (tf * (K1 + 1.0)) / (tf + K1 * (1.0 - B + (B * length) / avg))
}

/// 스니펫용 평문 — 사용자는 마크다운을 모른다. 기호와 코드 울타리 줄을 걷고 링크는 보이는 글자만
fn plain_text(body: &str) -> String {
    let apply = |text: String, steps: &[(Regex, &str)]| {
        steps.iter().fold(text, |text, (re, to)| {
            re.replace_all(&text, *to).into_owned()
        })
    };
    let text = strip_line_heads(body, fence_line);
    let text = apply(text, &LINK_STEPS);
    let text = strip_line_heads(&text, block_marker);
    apply(text, &MARK_STEPS)
}

/// UTF-16 위치로 자른다(JS `slice` 와 같다)
fn slice16(units: &[u16], start: usize, end: usize) -> String {
    String::from_utf16_lossy(&units[start.min(units.len())..end.min(units.len())])
}

fn index16(haystack: &str, needle: &str) -> Option<usize> {
    haystack.find(needle).map(|at| utf16_len(&haystack[..at]))
}

/// 첫 일치 주변 ±60자 — 구절이 없으면 본문에 걸린 가장 긴 토큰
fn snippet(body: &str, phrase: &str, terms: &[String]) -> String {
    let units: Vec<u16> = body.encode_utf16().collect();
    let lower = body.to_lowercase();
    let mut by_length: Vec<&String> = terms.iter().collect();
    by_length.sort_by_key(|t| std::cmp::Reverse(utf16_len(t)));
    let needle = std::iter::once(phrase)
        .chain(by_length.into_iter().map(String::as_str))
        .find(|t| lower.contains(t));
    let Some(needle) = needle else {
        return slice16(&units, 0, 80);
    };
    let at = index16(&lower, needle).unwrap_or(0);
    let start = at.saturating_sub(60);
    let end = (at + utf16_len(needle) + 60).min(units.len());
    slice16(&units, start, end)
}

/// 세는 글 — 소문자 제목(+파일 이름)·본문과 그 길이. 문서가 바뀌지 않으면 다시 만들지 않는다
pub(crate) struct SearchText {
    title: String,
    body: String,
    title_len: usize,
    body_len: usize,
}

impl SearchText {
    pub(crate) fn new(title: &str, slug: &str, body: &str) -> Self {
        let title = format!("{title} {slug}").to_lowercase();
        let body = body.to_lowercase();
        Self {
            title_len: utf16_len(&title),
            body_len: utf16_len(&body),
            title,
            body,
        }
    }
}

/// 검색이 보는 문서 하나 — 글은 빌려 온다
pub(crate) struct SearchEntry<'a> {
    pub rel: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    pub tags: &'a [String],
    pub text: &'a SearchText,
}

fn texts_of(pages: &[SearchablePage]) -> Vec<SearchText> {
    par_map(pages, |p| SearchText::new(&p.title, &p.slug, &p.body))
}

fn entries_of<'a>(pages: &'a [SearchablePage], texts: &'a [SearchText]) -> Vec<SearchEntry<'a>> {
    pages
        .iter()
        .zip(texts)
        .map(|(p, text)| SearchEntry {
            rel: &p.rel,
            title: &p.title,
            body: &p.body,
            tags: &p.tags,
            text,
        })
        .collect()
}

/// 검색 — 빈 질의·불용어만 쓴 질의는 0건. 점수 순, 같으면 경로 순
pub fn search_pages(pages: &[SearchablePage], query: &str, limit: usize) -> Vec<SearchHit> {
    let texts = texts_of(pages);
    let entries = entries_of(pages, &texts);
    rank(&entries.iter().collect::<Vec<_>>(), query, limit)
}

fn rank(entries: &[&SearchEntry<'_>], query: &str, limit: usize) -> Vec<SearchHit> {
    let phrase = query.trim().to_lowercase();
    if phrase.is_empty() || limit == 0 {
        return Vec::new();
    }
    let tokens = tokenize_query(&phrase);
    if tokens.is_empty() && HAS_WORD_RE.is_match(&phrase) {
        return Vec::new();
    }
    // 구절 자체도 한 항이다 — 토큰화가 기호를 떨군 질의(`c++`)의 리터럴 일치를 올린다
    let mut terms: Vec<String> = Vec::new();
    for t in tokens.into_iter().chain(std::iter::once(phrase.clone())) {
        if !terms.contains(&t) {
            terms.push(t);
        }
    }
    let finders: Vec<Finder<'_>> = terms.iter().map(|t| Finder::new(t.as_str())).collect();
    #[allow(clippy::cast_precision_loss)]
    let count = entries.len().max(1) as f64;
    #[allow(clippy::cast_precision_loss)]
    let avg_title = entries.iter().map(|e| e.text.title_len).sum::<usize>() as f64 / count;
    #[allow(clippy::cast_precision_loss)]
    let avg_body = entries.iter().map(|e| e.text.body_len).sum::<usize>() as f64 / count;
    let tf: Vec<Vec<(u32, u32)>> = par_map(entries, |entry| {
        finders
            .iter()
            .map(|t| {
                (
                    count_literal(&entry.text.title, t),
                    count_literal(&entry.text.body, t),
                )
            })
            .collect()
    });
    #[allow(clippy::cast_precision_loss)]
    let n_docs = entries.len() as f64;
    let idf: Vec<f64> = (0..terms.len())
        .map(|ti| {
            #[allow(clippy::cast_precision_loss)]
            let df = tf.iter().filter(|row| row[ti].0 + row[ti].1 > 0).count() as f64;
            ((n_docs - df + 0.5) / (df + 0.5) + 1.0).ln()
        })
        .collect();
    let mut scored: Vec<(usize, f64)> = Vec::new();
    for (di, row) in tf.iter().enumerate() {
        let text = entries[di].text;
        let mut score = 0.0;
        for (ti, (title_tf, body_tf)) in row.iter().enumerate() {
            score += idf[ti]
                * (TITLE_BOOST * term_weight(*title_tf, text.title_len, avg_title)
                    + term_weight(*body_tf, text.body_len, avg_body));
        }
        if score > 0.0 {
            scored.push((di, score));
        }
    }
    let collator = Collator::new();
    let order = |a: &(usize, f64), b: &(usize, f64)| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| collator.cmp(entries[a.0].rel, entries[b.0].rel))
            // 같은 경로가 둘이면 준 순서(안정 정렬과 같은 답)
            .then_with(|| a.0.cmp(&b.0))
    };
    // 보일 것만 줄 세운다 — 걸린 문서 전부를 정렬하지 않는다
    if scored.len() > limit {
        scored.select_nth_unstable_by(limit - 1, order);
        scored.truncate(limit);
    }
    scored.sort_unstable_by(order);
    scored
        .into_iter()
        .map(|(di, score)| {
            let entry = entries[di];
            SearchHit {
                rel: entry.rel.to_string(),
                title: entry.title.to_string(),
                score,
                snippet: snippet(&plain_text(entry.body), &phrase, &terms),
            }
        })
        .collect()
}

/// 기본 검색 결과 수
pub const DEFAULT_LIMIT: usize = 20;

/// 보관함 검색 한 번 — `#태그` 는 거르개(모두 가진 문서만), 남은 글로 그 안에서 찾는다. 태그만이면 제목순
pub fn search_vault(pages: &[SearchablePage], query: &str, limit: Option<usize>) -> Vec<SearchHit> {
    let texts = texts_of(pages);
    search_entries(&entries_of(pages, &texts), query, limit)
}

pub(crate) fn search_entries(
    entries: &[SearchEntry<'_>],
    query: &str,
    limit: Option<usize>,
) -> Vec<SearchHit> {
    if query.trim().is_empty() {
        return Vec::new();
    }
    let n = limit.filter(|n| *n > 0).unwrap_or(DEFAULT_LIMIT);
    let (tags, rest) = crate::tags::split_tag_query(query);
    let filtered: Vec<&SearchEntry<'_>> = entries
        .iter()
        .filter(|e| tags.iter().all(|tag| crate::tags::has_tag(e.tags, tag)))
        .collect();
    if !tags.is_empty() && rest.is_empty() {
        let collator = Collator::new();
        let mut sorted = filtered;
        sorted.sort_by(|a, b| collator.cmp(a.title, b.title));
        return sorted
            .into_iter()
            .take(n)
            .map(|entry| {
                let line = entry
                    .body
                    .split('\n')
                    .find(|l| {
                        let lower = l.to_lowercase();
                        tags.iter().any(|tag| lower.contains(&format!("#{tag}")))
                    })
                    .unwrap_or("");
                SearchHit {
                    rel: entry.rel.to_string(),
                    title: entry.title.to_string(),
                    score: 1.0,
                    snippet: line.trim().to_string(),
                }
            })
            .collect();
    }
    rank(&filtered, if tags.is_empty() { query } else { &rest }, n)
}
