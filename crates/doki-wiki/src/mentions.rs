//! 링크 없는 언급 — 다른 문서가 이 페이지 이름을 링크 없이 적은 줄(Electron 판 `src/shared/wiki/link-gaps.ts`
//! unlinkedMentions). 링크·코드·URL 안의 이름은 언급이 아니다. 영문·숫자로 시작·끝나는 이름은 단어 경계로만 찾는다.
//! ui-hangul-ignore: 개발자 주석

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use specta::Type;

use crate::parse::WIKILINK_RE;

static MASK_CODE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"`[^`]*`").expect("code pattern"));
static MASK_MD_LINK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[[^\]]*\]\([^)]*\)").expect("md link pattern"));
static MASK_URL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"https?://\S+").expect("url pattern"));
static FENCE_LINE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(```|~~~)").expect("fence pattern"));
static HEADING_LINE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*#{1,6}\s").expect("heading pattern"));

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct Mention {
    pub rel: String,
    pub title: String,
    /// 본문(속성 블록 뒤) 0-based 줄 번호
    pub line: u32,
    pub term: String,
    pub snippet: String,
}

/// 찾을 이름 — 제목과 파일 이름(두 글자 이상), 긴 것부터(UTF-16 길이, 같으면 먼저 나온 것)
pub fn mention_terms(title: &str, slug: &str) -> Vec<String> {
    let base = slug.rsplit('/').next().unwrap_or(slug).trim();
    let mut terms: Vec<String> = Vec::new();
    for t in [title.trim(), base] {
        if !terms.iter().any(|x| x == t) {
            terms.push(t.to_string());
        }
    }
    terms.retain(|t| t.chars().count() >= 2);
    terms.sort_by_key(|t| std::cmp::Reverse(t.encode_utf16().count()));
    terms
}

/// 같은 UTF-16 길이의 빈칸으로 가린다(옛 판 `' '.repeat(m.length)`)
fn mask(line: &str, re: &Regex) -> String {
    re.replace_all(line, |caps: &regex::Captures<'_>| {
        " ".repeat(caps[0].encode_utf16().count())
    })
    .into_owned()
}

fn mask_line(line: &str) -> String {
    let line = mask(line, &WIKILINK_RE);
    let line = mask(&line, &MASK_CODE_RE);
    let line = mask(&line, &MASK_MD_LINK_RE);
    mask(&line, &MASK_URL_RE)
}

/// 같은 바이트 수의 빈칸으로 가린다 — 가린 줄에서 찾은 자리를 원문 줄에 그대로 쓸 수 있다
fn mask_bytes(line: &str, re: &Regex) -> String {
    re.replace_all(line, |caps: &regex::Captures<'_>| " ".repeat(caps[0].len()))
        .into_owned()
}

fn mask_line_bytes(line: &str) -> String {
    let line = mask_bytes(line, &WIKILINK_RE);
    let line = mask_bytes(&line, &MASK_CODE_RE);
    let line = mask_bytes(&line, &MASK_MD_LINK_RE);
    mask_bytes(&line, &MASK_URL_RE)
}

struct Term {
    term: String,
    re: Regex,
    lead: bool,
    tail: bool,
}

fn ascii_word(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_ascii_alphanumeric())
}

/// 볼트 길잡이 문서 이름(템플릿 `wiki/INDEX.md`·폴더마다 `README.md` …) — 소문자로 적은 "index"·"readme" 는 흔한 말이라
/// 이 이름들만 대소문자까지 맞춰 찾는다(INDEX 문서에 "링크 없이 이름을 적은 곳" 이 38개 쌓였다, 2026-12-02)
const HUB_NAMES: [&str; 4] = ["INDEX", "README", "TOPIC_MAP", "VAULT_MEMORY"];

fn exact_case(term: &str) -> bool {
    HUB_NAMES.contains(&term)
}

impl Term {
    /// 이름이 너무 길어 정규식이 크기 상한을 넘으면 None — 그 이름으로는 찾지 않는다(속성 블록은 믿을 수 없는 입력)
    fn new(term: &str) -> Option<Self> {
        Some(Self {
            term: term.to_string(),
            re: Regex::new(&format!(
                "{}{}",
                if exact_case(term) { "" } else { "(?i)" },
                regex::escape(term)
            ))
            .ok()?,
            lead: ascii_word(term.chars().next()),
            tail: ascii_word(term.chars().next_back()),
        })
    }

    /// 옛 판 `(?<![A-Za-z0-9])term(?![A-Za-z0-9])` — Rust regex 에 둘러보기가 없어 맞은 자리마다 앞뒤를 본다
    fn found_in(&self, text: &str) -> bool {
        self.find_in(text).is_some()
    }

    /// 첫 자리(바이트 범위)
    fn find_in(&self, text: &str) -> Option<(usize, usize)> {
        let mut from = 0;
        while let Some(m) = self.re.find_at(text, from) {
            let before = text[..m.start()].chars().next_back();
            let after = text[m.end()..].chars().next();
            if !(self.lead && ascii_word(before)) && !(self.tail && ascii_word(after)) {
                return Some((m.start(), m.end()));
            }
            // 겹치는 다음 후보도 본다 — 한 글자만 넘긴다
            from = m.start() + text[m.start()..].chars().next().map_or(1, char::len_utf8);
        }
        None
    }
}

/// 언급 찾기 대상 문서 — 본문은 속성 블록 뒤
pub struct MentionDoc<'a> {
    pub rel: &'a str,
    pub title: &'a str,
    pub body: &'a str,
}

/// 다른 문서에서 이 페이지 이름을 링크 없이 적은 줄 — 줄마다 하나, 최대 `limit` 개
pub fn unlinked_mentions(
    target_rel: &str,
    title: &str,
    slug: &str,
    docs: &[MentionDoc<'_>],
    limit: usize,
) -> Vec<Mention> {
    let terms: Vec<Term> = mention_terms(title, slug)
        .iter()
        .filter_map(|t| Term::new(t))
        .collect();
    if terms.is_empty() {
        return Vec::new();
    }
    let lowered: Vec<String> = terms.iter().map(|t| t.term.to_lowercase()).collect();
    // 연속 공백이 든 이름은 가리며 생긴 공백과 만날 수 있어 줄 거르기를 쓰지 않는다
    let prefilterable = lowered.iter().all(|t| {
        let chars: Vec<char> = t.chars().collect();
        !chars
            .windows(2)
            .any(|w| w[0].is_whitespace() && w[1].is_whitespace())
    });
    let mut out = Vec::new();
    for doc in docs {
        if doc.rel == target_rel {
            continue;
        }
        let mut fenced = false;
        for (i, line) in doc.body.split('\n').enumerate() {
            if FENCE_LINE_RE.is_match(line) {
                fenced = !fenced;
                continue;
            }
            if fenced || HEADING_LINE_RE.is_match(line) {
                continue;
            }
            if prefilterable {
                let lower = line.to_lowercase();
                if !lowered.iter().any(|t| lower.contains(t.as_str())) {
                    continue;
                }
            }
            let masked = mask_line(line);
            let Some(hit) = terms.iter().find(|t| t.found_in(&masked)) else {
                continue;
            };
            out.push(Mention {
                rel: doc.rel.to_string(),
                title: doc.title.to_string(),
                line: u32::try_from(i).unwrap_or(u32::MAX),
                term: hit.term.clone(),
                snippet: line.trim().to_string(),
            });
            if out.len() >= limit {
                return out;
            }
        }
    }
    out
}

/// 본문 `line_in_body` 줄의 첫 언급을 링크로 바꾼 글(Electron 판 `linkMention`) — 보이는 글이 대상과 같으면 `[[보이는 글]]`,
/// 다르면 `[[대상|보이는 글]]`. `body_offset` = 속성 블록 바이트 길이. 그 줄에 언급이 없으면 None
pub fn link_mention(
    text: &str,
    body_offset: usize,
    line_in_body: usize,
    term: &str,
    link_target: &str,
) -> Option<String> {
    let (head, body) = text.split_at(body_offset.min(text.len()));
    let mut lines: Vec<String> = body.split('\n').map(str::to_string).collect();
    let line = lines.get(line_in_body)?;
    let (start, end) = Term::new(term)?.find_in(&mask_line_bytes(line))?;
    let shown = &line[start..end];
    let link = if shown.to_lowercase() == link_target.to_lowercase() {
        format!("[[{shown}]]")
    } else {
        format!("[[{link_target}|{shown}]]")
    };
    let next = format!("{}{link}{}", &line[..start], &line[end..]);
    lines[line_in_body] = next;
    Some(format!("{head}{}", lines.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hub_name_is_found_only_in_the_same_case() {
        let docs = [MentionDoc {
            rel: "wiki/b.md",
            title: "b",
            body: "the org index lives here\nsee INDEX first",
        }];
        let found = unlinked_mentions("wiki/INDEX.md", "INDEX", "INDEX", &docs, 10);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].line, 1);
        let mixed = unlinked_mentions("wiki/x.md", "Wiki Index", "x", &docs, 10);
        assert!(mixed.is_empty());
    }

    #[test]
    fn a_name_too_long_for_a_pattern_is_skipped_instead_of_panicking() {
        let title = "가a".repeat(500_000);
        let docs = [MentionDoc {
            rel: "wiki/b.md",
            title: "b",
            body: "AI 를 적은 줄",
        }];
        let found = unlinked_mentions("wiki/AI.md", &title, "AI", &docs, 10);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].term, "AI");
    }
}
