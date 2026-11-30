//! 웹 페이지 HTML → markdown. Readability(legible) 로 본문을 고르고 turndown 판(htmd)으로 옮긴다 —
//! Electron 판 `htmlToMarkdown`(JSDOM + Readability + turndown)과 같은 길. 제목은 맨 위 `# 제목`.
//! DOM 을 짓는 길은 깊이 중첩된 페이지에서 입력 크기의 제곱으로 느려진다(리뷰 실측: div 4000겹 5.9초, 2만 겹은 30초 넘게) —
//! 겹·태그 수가 상한을 넘으면 DOM 없이 한 번 훑는 글 뽑기(Electron 판 `htmlToText` 와 같은 규칙)로 바꾼다.
//! ui-hangul-ignore: 개발자 주석

use crate::markdown::cap_text;
use crate::{ClipError, Extracted};

/// DOM 길로 보낼 수 있는 최대 중첩 깊이·태그 수 — 실물 기사 페이지는 깊이 수십, 태그 수천이다
const MAX_DEPTH: usize = 256;
const MAX_TAGS: usize = 20_000;

const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

/// "start 뒤 첫 `>`" 를 앞으로만 움직이며 찾는다 — `>` 없는 `<` 가 수십만 개여도 전체가 한 번 훑기다
struct NextGt<'a> {
    bytes: &'a [u8],
    found: Option<usize>,
    searched_to: usize,
}

impl<'a> NextGt<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            bytes: text.as_bytes(),
            found: None,
            searched_to: 0,
        }
    }

    fn at(&mut self, start: usize) -> Option<usize> {
        if let Some(gt) = self.found
            && gt >= start
        {
            return Some(gt);
        }
        let from = start.max(self.searched_to);
        match self
            .bytes
            .get(from..)
            .and_then(|rest| rest.iter().position(|b| *b == b'>'))
        {
            Some(off) => {
                self.found = Some(from + off);
                self.searched_to = from + off;
                self.found
            }
            None => {
                self.found = None;
                self.searched_to = self.bytes.len();
                None
            }
        }
    }
}

/// (최대 중첩 깊이, 태그 수) — 짝이 안 맞는 태그는 대충 센다. 상한 판정에만 쓴다
fn shape(html: &str) -> (usize, usize) {
    let bytes = html.as_bytes();
    let (mut depth, mut max_depth, mut tags) = (0usize, 0usize, 0usize);
    let mut gt = NextGt::new(html);
    let mut i = 0;
    while let Some(off) = html[i..].find('<') {
        let at = i + off + 1;
        i = at;
        let closing = bytes.get(at) == Some(&b'/');
        let start = if closing { at + 1 } else { at };
        let len = bytes[start..]
            .iter()
            .take_while(|b| b.is_ascii_alphanumeric())
            .count();
        if len == 0 {
            continue;
        }
        tags += 1;
        let name = html[start..start + len].to_ascii_lowercase();
        let self_closing = gt
            .at(start)
            .is_some_and(|end| html[start..end].ends_with('/'));
        if closing {
            depth = depth.saturating_sub(1);
        } else if !VOID.contains(&name.as_str()) && !self_closing {
            depth += 1;
            max_depth = max_depth.max(depth);
        }
    }
    (max_depth, tags)
}

pub fn extract(bytes: &[u8], url: Option<&str>) -> Result<Extracted, ClipError> {
    // 다른 형식처럼 변환 중 패닉이 명령 스레드로 번지지 않게 막는다
    std::panic::catch_unwind(|| convert(bytes, url))
        .map_err(|_| ClipError::Malformed("HTML converter panicked".into()))?
}

fn convert(bytes: &[u8], url: Option<&str>) -> Result<Extracted, ClipError> {
    let (title, md) = title_and_body(bytes, url)?;
    Ok(Extracted {
        text: cap_text(&format!("# {}\n\n{md}", title_or_default(&title))),
        images: 0,
    })
}

/// 자료 넣기용 — 제목(빈 글자일 수 있다)과 본문 markdown 을 따로. 본문은 글자 상한까지
pub fn page(bytes: &[u8], url: Option<&str>) -> Result<(String, String), ClipError> {
    let (title, md) = std::panic::catch_unwind(|| title_and_body(bytes, url))
        .map_err(|_| ClipError::Malformed("HTML converter panicked".into()))??;
    Ok((
        title.split_whitespace().collect::<Vec<_>>().join(" "),
        cap_text(&md),
    ))
}

fn title_and_body(bytes: &[u8], url: Option<&str>) -> Result<(String, String), ClipError> {
    let html = String::from_utf8_lossy(bytes);
    let (depth, tags) = shape(&html);
    if depth > MAX_DEPTH || tags > MAX_TAGS {
        return Ok(text::html_to_text(&html));
    }
    let (title, content) = match legible::parse(&html, url, None) {
        Ok(article) => (article.title, article.content),
        Err(err) => {
            // 본문을 고르지 못했다 — 페이지 전체를 옮긴다(사유는 남긴다)
            eprintln!("[doki-clip] readability failed, converting the whole page: {err}");
            (String::new(), html.to_string())
        }
    };
    let md = htmd::convert(&content).map_err(ClipError::malformed)?;
    Ok((title, md.trim().to_string()))
}

fn title_or_default(title: &str) -> String {
    let t = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        "clipping".to_string()
    } else {
        t
    }
}

/// DOM 없이 한 번 훑는 글 뽑기 — 본문은 `<article>`·`<main>`·`<body>` 순, 메뉴·바닥글·코드는 건너뛴다
mod text {
    const BLOCKS: &[&str] = &[
        "p",
        "div",
        "li",
        "ul",
        "ol",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "tr",
        "table",
        "br",
        "hr",
        "pre",
        "blockquote",
        "section",
        "article",
        "main",
        "header",
        "dt",
        "dd",
        "figcaption",
    ];
    const CELLS: &[&str] = &["td", "th"];
    const UNREAD: &[&str] = &[
        "script", "style", "noscript", "template", "svg", "nav", "aside", "footer",
    ];

    fn decoded(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(amp) = rest.find('&') {
            out.push_str(&rest[..amp]);
            let tail = &rest[amp..];
            // 바이트로 찾는다 — 12 바이트 자리가 한글 한가운데일 수 있다(`;` 위치는 글자 경계다)
            let end = tail.as_bytes()[..tail.len().min(12)]
                .iter()
                .position(|b| *b == b';');
            let replaced = end.and_then(|e| {
                let name = &tail[1..e];
                let ch = match name.to_ascii_lowercase().as_str() {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some(' '),
                    n if n.starts_with("#x") => u32::from_str_radix(&n[2..], 16)
                        .ok()
                        .and_then(char::from_u32),
                    n if n.starts_with('#') => n[1..].parse().ok().and_then(char::from_u32),
                    _ => None,
                };
                ch.map(|c| (c, e + 1))
            });
            match replaced {
                Some((c, len)) => {
                    out.push(c);
                    rest = &tail[len..];
                }
                None => {
                    out.push('&');
                    rest = &tail[1..];
                }
            }
        }
        out.push_str(rest);
        out
    }

    fn scan(html: &str, lower: &str, from: usize, to: usize) -> String {
        let mut out = String::new();
        let mut gt = super::NextGt::new(html);
        let mut at = from;
        while at < to {
            let Some(open) = html[at..to].find('<').map(|o| at + o) else {
                out.push_str(&html[at..to]);
                break;
            };
            out.push_str(&html[at..open]);
            if html[open..].starts_with("<!--") {
                at = html[open + 4..]
                    .find("-->")
                    .map_or(to, |e| open + 4 + e + 3);
                continue;
            }
            let closing = html.as_bytes().get(open + 1) == Some(&b'/');
            let start = if closing { open + 2 } else { open + 1 };
            let len = html.as_bytes()[start.min(html.len())..]
                .iter()
                .take_while(|b| b.is_ascii_alphanumeric() || **b == b'-')
                .count();
            let Some(close) = gt.at(open) else {
                out.push('<');
                at = open + 1;
                continue;
            };
            if len == 0 {
                out.push('<');
                at = open + 1;
                continue;
            }
            let name = lower[start..start + len].to_string();
            at = close + 1;
            if UNREAD.contains(&name.as_str()) && !closing {
                at = lower[at..]
                    .find(&format!("</{name}"))
                    .map_or(to, |e| at + e)
                    .min(to);
            } else if BLOCKS.contains(&name.as_str()) {
                out.push('\n');
            } else if CELLS.contains(&name.as_str()) {
                out.push(' ');
            }
        }
        let decoded = decoded(&out);
        let lines: Vec<String> = decoded
            .split('\n')
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect();
        let mut text = lines.join("\n");
        while text.contains("\n\n\n") {
            text = text.replace("\n\n\n", "\n\n");
        }
        text.trim().to_string()
    }

    fn inside(lower: &str, name: &str) -> Option<(usize, usize)> {
        let open = lower.find(&format!("<{name}"))?;
        let close = lower.rfind(&format!("</{name}"))?;
        (close > open).then_some((open, close))
    }

    pub fn html_to_text(html: &str) -> (String, String) {
        // 소문자 변환이 바이트 위치를 바꾸지 않게 ASCII 만 낮춘다
        let lower = html.to_ascii_lowercase();
        let title = lower
            .find("<title")
            .and_then(|o| lower[o..].find("</title").map(|c| (o, o + c)))
            .map(|(o, c)| scan(html, &lower, o, c).replace('\n', " "))
            .unwrap_or_default();
        let (from, to) = inside(&lower, "article")
            .or_else(|| inside(&lower, "main"))
            .or_else(|| inside(&lower, "body"))
            .unwrap_or((0, html.len()));
        (title, scan(html, &lower, from, to))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deeply_nested_page_falls_back_to_the_linear_scan() {
        let n = 20_000;
        let html = format!(
            "<html><head><title>깊은 페이지</title></head><body>{}본문 글{}</body></html>",
            "<div>".repeat(n),
            "</div>".repeat(n)
        );
        let started = std::time::Instant::now();
        let got = extract(html.as_bytes(), None).unwrap();
        assert!(
            started.elapsed().as_secs() < 5,
            "took {:?}",
            started.elapsed()
        );
        assert!(got.text.starts_with("# 깊은 페이지"), "{}", got.text);
        assert!(got.text.contains("본문 글"));
    }

    #[test]
    fn many_unclosed_tags_stay_linear() {
        // `>` 없는 `<` 가 이어지면 태그마다 파일 끝까지 찾던 길이 제곱이 된다(리뷰 실측: 20만 개 3.3초)
        let html = "<a".repeat(400_000);
        let started = std::time::Instant::now();
        let got = extract(html.as_bytes(), None).unwrap();
        assert!(
            started.elapsed().as_millis() < 2_000,
            "took {:?}",
            started.elapsed()
        );
        assert!(got.text.starts_with("# clipping"));
    }

    #[test]
    fn ampersand_before_hangul_in_the_fallback_does_not_panic() {
        // 폴백이 켜지는 큰 페이지(태그 2만 초과) + `&` 바로 뒤 한글 — 12 바이트 자리가 글자 한가운데다
        let html = format!(
            "<title>큰 페이지</title><body>{}<p>a &가나다라마 b R&D를 한다</p></body>",
            "<p>".repeat(20_001)
        );
        let got = extract(html.as_bytes(), None).unwrap();
        assert!(
            got.text.contains("a &가나다라마 b R&D를 한다"),
            "{}",
            got.text
        );
    }

    #[test]
    fn linear_scan_skips_menus_and_decodes_entities() {
        let (title, text) = text::html_to_text(
            "<title>제목 &amp; 부제</title><nav>메뉴</nav><main><p>첫 줄</p><p>둘째&nbsp;줄 &#xAC00;</p></main>",
        );
        assert_eq!(title, "제목 & 부제");
        assert_eq!(text, "첫 줄\n\n둘째 줄 가");
    }
}
