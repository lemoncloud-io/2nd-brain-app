//! 중복 페이지 합치기의 순수 부분 — 남길·지울 페이지를 고르고, 합친 글과 링크를 고친 글을 만든다(`merge-pages.ts`).
//! 파일은 [`crate::apply`] 가 쓰고 커밋한다. 합친 본문은 엔진 제안이고 여기서는 손대지 않는다.
//! ui-hangul-ignore: 개발자 주석·AI 프롬프트

use std::collections::HashSet;
use std::sync::LazyLock;

use doki_engine::{EngineEvent, FailReason};
use doki_wiki::{
    FrontmatterError, LinkResolver, PageRef, WIKILINK_RE, frontmatter_length, parse_wiki_page,
};
use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use specta::Type;
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergePage {
    pub rel: String,
    pub slug: String,
    pub title: String,
    pub text: String,
}

/// 합칠 수 있는 경로 — `wiki/` 아래 .md, 조각에 `.`·`..`·빈칸 없음(`wiki/../VAULT_RULES.md` 같은 우회를 막는다)
pub fn is_wiki_page_path(rel: &str) -> bool {
    rel.starts_with("wiki/")
        && rel.len() > "wiki/".len() + ".md".len()
        && rel.ends_with(".md")
        && !rel.contains('\n')
        && rel
            .split('/')
            .all(|s| !s.is_empty() && s != "." && s != "..")
}

/// 맨 위 속성 블록을 뗀 본문 — 합친 글의 속성은 남길 페이지 것을 쓴다
pub fn body_of(text: &str) -> &str {
    &text[frontmatter_length(text)..]
}

/// 화면·커밋 제목에 쓰는 페이지 이름 — 경로의 마지막 조각
pub fn page_name(rel: &str) -> String {
    let lower = rel.to_ascii_lowercase();
    let stem = if lower.ends_with(".md") {
        &rel[..rel.len() - 3]
    } else {
        rel
    };
    stem.rsplit('/').next().unwrap_or(stem).to_string()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeEdit {
    pub rel: String,
    pub text: String,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergePlan {
    /// 남길 페이지의 새 글 — 속성 + 합친 본문, aliases 에 옛 이름들
    pub keep_text: String,
    /// 링크를 고친 다른 문서 — 고칠 링크가 있는 것만
    pub edits: Vec<MergeEdit>,
}

/// 옛 이름을 aliases 에 넣지 못한 이유 — 문장은 화면 사전(속성 블록을 못 읽음·이름: 값 모양 아님)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum AliasRefusal {
    Unreadable,
    NotMap,
}

static FENCE_MARK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(`{3,}|~{3,})").expect("fence marker"));
static MASK_CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"`[^`]*`").expect("inline code"));
static MASK_MD_LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[[^\]]*\]\([^)]*\)").expect("markdown link"));
static MASK_URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https?://\S+").expect("url"));

/// 가린 자리 안의 링크는 링크가 아니다 — 같은 바이트 길이로 가려 원문 위치가 그대로 맞는다
fn mask_line(line: &str) -> String {
    let blank = |caps: &regex::Captures<'_>| " ".repeat(caps[0].len());
    let line = MASK_CODE.replace_all(line, blank);
    let line = MASK_MD_LINK.replace_all(&line, blank);
    MASK_URL.replace_all(&line, blank).into_owned()
}

/// `drop_rel` 로 풀리는 위키링크를 `keep_name` 으로 바꾼다 — `#제목`·`|별칭`·`![[…]]` 는 그대로 둔다.
/// 코드 블록(``` ~~~ — 연 표식과 같은 문자로 같거나 긴 줄이 닫는다)·인라인 코드·URL 안은 건드리지 않는다.
/// 표 안의 `[[이름\|별칭]]` 은 이름 끝의 `\` 를 떼고 풀고, 바꿀 때는 그대로 둔다
pub fn rewrite_links(
    text: &str,
    resolver: &LinkResolver,
    drop_rel: &str,
    keep_name: &str,
) -> (String, u32) {
    let mut count = 0;
    let mut fence: Option<String> = None;
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            let marker = FENCE_MARK.captures(line).map(|caps| caps[1].to_string());
            if fence.is_none() && marker.is_none() && !line.contains("[[") {
                return line.to_string();
            }
            if let Some(open) = &fence {
                if let Some(mark) = &marker
                    && mark.as_bytes()[0] == open.as_bytes()[0]
                    && mark.len() >= open.len()
                {
                    fence = None;
                }
                return line.to_string();
            }
            if let Some(mark) = marker {
                fence = Some(mark);
                return line.to_string();
            }
            let masked = mask_line(line);
            let mut out = String::new();
            let mut at = 0;
            for caps in WIKILINK_RE.captures_iter(&masked) {
                let (Some(whole), Some(raw)) = (caps.get(0), caps.get(1)) else {
                    continue;
                };
                let target = raw.as_str().strip_suffix('\\').unwrap_or(raw.as_str());
                if resolver.resolve(target.trim()) != Some(drop_rel) {
                    continue;
                }
                let start = whole.start() + 2;
                out.push_str(&line[at..start]);
                out.push_str(keep_name);
                at = start + target.len();
                count += 1;
            }
            out.push_str(&line[at..]);
            out
        })
        .collect();
    (lines.join("\n"), count)
}

fn refs(docs: &[MergePage]) -> Vec<PageRef> {
    docs.iter()
        .map(|d| PageRef {
            rel: d.rel.clone(),
            slug: d.slug.clone(),
        })
        .collect()
}

fn links_to(docs: &[MergePage], resolver: &LinkResolver, rel: &str) -> u32 {
    docs.iter()
        .filter(|d| d.rel != rel)
        .map(|d| rewrite_links(&d.text, resolver, rel, "").1)
        .sum()
}

/// 남길 페이지 — 더 많이 가리켜지는 쪽(고칠 링크가 적다), 같으면 글이 긴 쪽, 그것도 같으면 경로순 앞.
/// 돌려주는 값은 (남길, 지울)
pub fn pick_keep<'a>(
    a: &'a MergePage,
    b: &'a MergePage,
    docs: &[MergePage],
) -> (&'a MergePage, &'a MergePage) {
    let resolver = LinkResolver::new(&refs(docs));
    let units = |text: &str| text.encode_utf16().count();
    let order = links_to(docs, &resolver, &b.rel)
        .cmp(&links_to(docs, &resolver, &a.rel))
        .then_with(|| units(&b.text).cmp(&units(&a.text)))
        .then_with(|| doki_wiki::Collator::new().cmp(&a.rel, &b.rel));
    if order.is_le() { (a, b) } else { (b, a) }
}

fn list_of(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        Some(Value::String(s)) if !s.trim().is_empty() => vec![s.clone()],
        _ => Vec::new(),
    }
}

fn aliases_of(page: &MergePage) -> Vec<String> {
    let parsed = parse_wiki_page(&page.rel, &page.text);
    list_of(parsed.frontmatter.as_ref().and_then(|f| f.get("aliases")))
}

static PLAIN_SCALAR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[\p{L}\p{N}_][\p{L}\p{N}_ .()/+-]*$").expect("plain yaml scalar")
});
static YAML_SPECIAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(true|false|yes|no|on|off|null|~|[-+]?[0-9][0-9_.,:e+-]*|\.inf|\.nan)$")
        .expect("yaml special scalar")
});

/// YAML 목록 한 칸 — 그대로 읽히는 이름은 그대로, 아니면 큰따옴표(JSON 문자열은 YAML 큰따옴표 값이다)
fn yaml_item(name: &str) -> String {
    if PLAIN_SCALAR.is_match(name) && !name.ends_with(' ') && !YAML_SPECIAL.is_match(name) {
        name.to_string()
    } else {
        serde_json::to_string(name).unwrap_or_else(|_| format!("{name:?}"))
    }
}

/// 맨 위 속성의 `aliases` 를 목록으로 바꾼다 — 다른 속성 줄은 그대로 둔다. 쓴 뒤 다시 읽어 같은 목록인지 확인한다
pub fn set_aliases(text: &str, names: &[String]) -> Result<String, AliasRefusal> {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let block: Vec<String> = std::iter::once("aliases:".to_string())
        .chain(names.iter().map(|n| format!("  - {}", yaml_item(n))))
        .collect();
    let len = frontmatter_length(text);
    let out = if len == 0 {
        format!("---{eol}{}{eol}---{eol}{text}", block.join(eol))
    } else {
        match parse_wiki_page("x.md", text).frontmatter_error {
            Some(FrontmatterError::NotMap) => return Err(AliasRefusal::NotMap),
            Some(FrontmatterError::Invalid { .. }) => return Err(AliasRefusal::Unreadable),
            None => {}
        }
        let head = &text[..len];
        let rest = &text[len..];
        // 머리 = "---\n" + 속성 줄들 + "\n---" + 줄바꿈(있으면)
        let open_end = head.find('\n').map_or(head.len(), |i| i + 1);
        let close_start = head[..head.len()]
            .trim_end_matches(['\n', '\r'])
            .rfind('\n')
            .map_or(open_end, |i| i + 1);
        let inner = &head[open_end..close_start];
        let mut lines: Vec<&str> = inner.split_inclusive('\n').collect();
        let key = lines.iter().position(|l| {
            let l = l.trim_end_matches(['\n', '\r']);
            l.strip_prefix("aliases")
                .is_some_and(|after| after.trim_start().starts_with(':'))
        });
        let new_block = format!("{}{eol}", block.join(eol));
        let mut out_inner = String::new();
        match key {
            Some(at) => {
                let mut end = at + 1;
                while end < lines.len() {
                    let l = lines[end];
                    let continues = l.starts_with([' ', '\t'])
                        || l.starts_with("- ")
                        || l.trim_end_matches(['\n', '\r']) == "-"
                        || l.trim().is_empty();
                    if !continues {
                        break;
                    }
                    end += 1;
                }
                // 블록 뒤 빈 줄은 다음 속성 앞 자리로 남긴다
                while end > at + 1 && lines[end - 1].trim().is_empty() {
                    end -= 1;
                }
                let tail = lines.split_off(end);
                lines.truncate(at);
                out_inner.extend(lines.iter().copied());
                out_inner.push_str(&new_block);
                out_inner.extend(tail.iter().copied());
            }
            None => {
                out_inner.push_str(inner);
                if !inner.is_empty() && !inner.ends_with('\n') {
                    out_inner.push_str(eol);
                }
                out_inner.push_str(&new_block);
            }
        }
        format!(
            "{}{}{}{}",
            &head[..open_end],
            out_inner,
            &head[close_start..],
            rest
        )
    };
    let reread = parse_wiki_page("x.md", &out);
    let got = list_of(reread.frontmatter.as_ref().and_then(|f| f.get("aliases")));
    if reread.frontmatter_error.is_some() || got != names {
        return Err(AliasRefusal::Unreadable);
    }
    Ok(out)
}

/// 합친 결과 — 남길 페이지의 속성은 그대로 두고 본문만 `body` 로, aliases 에 지울 페이지의 제목·별칭을 더한다.
/// `docs` = 링크를 고칠 문서들(두 페이지를 포함해도 된다 — 지울 페이지는 건너뛴다)
pub fn plan_merge(
    keep: &MergePage,
    drop: &MergePage,
    docs: &[MergePage],
    body: &str,
) -> Result<MergePlan, AliasRefusal> {
    let resolver = LinkResolver::new(&refs(docs));
    // 남길 페이지를 거는 이름 — 지울 페이지를 뺀 나머지에서 basename 이 하나뿐이면 basename, 겹치면 경로형
    let base_of = |slug: &str| -> String {
        slug.rsplit('/')
            .next()
            .unwrap_or(slug)
            .nfc()
            .collect::<String>()
            .to_lowercase()
    };
    let base = keep.slug.rsplit('/').next().unwrap_or(&keep.slug);
    let twins = docs
        .iter()
        .filter(|d| d.rel != drop.rel && base_of(&d.slug) == base_of(&keep.slug))
        .count();
    let keep_name = if twins == 1 { base } else { keep.slug.as_str() };

    let head = &keep.text[..frontmatter_length(&keep.text)];
    let aliases = aliases_of(keep);
    let drop_names: Vec<String> = std::iter::once(drop.title.clone())
        .chain(aliases_of(drop))
        .collect();
    let added: Vec<String> = drop_names
        .into_iter()
        .filter(|n| *n != keep.title && !aliases.contains(n))
        .collect();
    // 합친 본문은 엔진 답이라 LF 다 — 남길 파일이 CRLF 면 그 줄바꿈에 맞춘다
    let eol = if keep.text.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut merged = format!("{head}{}", body.replace("\r\n", "\n").replace('\n', eol));
    if !added.is_empty() {
        // 옛 이름이 남지 않으면 그 이름의 링크·검색이 끊긴다 — 못 넣으면 합치지 않는다
        let mut seen = HashSet::new();
        let all: Vec<String> = aliases
            .into_iter()
            .chain(added)
            .filter(|n| seen.insert(n.clone()))
            .collect();
        merged = set_aliases(&merged, &all)?;
    }
    let mut edits = Vec::new();
    for doc in docs {
        if doc.rel == drop.rel || doc.rel == keep.rel {
            continue;
        }
        let (text, count) = rewrite_links(&doc.text, &resolver, &drop.rel, keep_name);
        if count > 0 {
            edits.push(MergeEdit {
                rel: doc.rel.clone(),
                text,
                count,
            });
        }
    }
    let keep_text = rewrite_links(&merged, &resolver, &drop.rel, keep_name).0;
    Ok(MergePlan { keep_text, edits })
}

const OPEN: &str = "<merged>";
const CLOSE: &str = "</merged>";

fn fence(tag: &str, text: &str) -> String {
    let close = format!("</{tag}>");
    format!(
        "<{tag}>\n{}\n</{tag}>",
        text.replace(&close, &format!("</{tag} >"))
    )
}

/// 합치기를 시키는 프롬프트 — 남길 쪽 제목·구성을 따른다
pub fn merge_prompt(
    keep_title: &str,
    keep_text: &str,
    drop_title: &str,
    drop_text: &str,
) -> String {
    [
        "같은 개념을 다루는 위키 페이지 두 개를 한 페이지로 합쳐라.".to_string(),
        "두 페이지의 사실을 하나도 빠뜨리지 말고, 두 페이지에 없는 주장은 더하지 마라. 겹치는 문장은 한 번만 쓴다.".to_string(),
        format!("남는 페이지는 <keep>({keep_title})이다. 그 페이지의 제목·구성을 따르고 <drop>({drop_title})의 내용을 알맞은 자리에 넣어라."),
        "맨 위 속성 블록(--- 사이)은 쓰지 마라 — 본문만. 마크다운·위키링크([[ ]]) 모양은 지킨다.".to_string(),
        "파일을 쓰거나 수정하지 마라 — 합친 본문을 <merged> 와 </merged> 사이에 한 번만 내라. 설명은 붙이지 않는다.".to_string(),
        String::new(),
        fence("keep", body_of(keep_text)),
        fence("drop", body_of(drop_text)),
    ]
    .join("\n")
}

/// 답에서 합친 본문 — 표식이 없으면 None. 엔진이 속성 블록을 붙였으면 떼어 낸다
pub fn parse_merged(text: &str) -> Option<String> {
    let start = text.find(OPEN)?;
    let end = text.rfind(CLOSE)?;
    if end < start + OPEN.len() {
        return None;
    }
    let inner = &text[start + OPEN.len()..end];
    let inner = inner
        .strip_prefix("\r\n")
        .or_else(|| inner.strip_prefix('\n'))
        .unwrap_or(inner);
    let body = body_of(inner);
    if body.trim().is_empty() {
        return None;
    }
    Some(format!("{}\n", body.trim_end()))
}

/// 합치기 제안 실행의 이벤트를 모은다 — 글은 그대로 잇는다
#[derive(Debug, Default)]
pub struct MergeAnswer {
    text: String,
    done: bool,
    canceled: bool,
    failed: Option<(Option<FailReason>, String)>,
}

/// 제안이 안 된 이유 — [`crate::MergeFailure`] 로 옮겨진다
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnswerFailure {
    Stopped,
    Engine { reason: FailReason, detail: String },
    Error { message: String },
    Unreadable,
    CutOff,
}

impl MergeAnswer {
    pub fn push(&mut self, event: &EngineEvent) {
        if self.failed.is_some() || self.canceled {
            return;
        }
        match event {
            EngineEvent::Text { text } => self.text.push_str(text),
            EngineEvent::Error { message } => self.failed = Some((None, message.clone())),
            EngineEvent::Fail { reason, detail } => {
                self.failed = Some((Some(*reason), detail.clone()));
            }
            EngineEvent::Done { canceled, .. } => {
                if *canceled {
                    self.canceled = true;
                } else {
                    self.done = true;
                }
            }
            _ => {}
        }
    }

    pub fn finish(self) -> Result<String, AnswerFailure> {
        if let Some((reason, detail)) = self.failed {
            return Err(match reason {
                Some(reason) => AnswerFailure::Engine { reason, detail },
                None => AnswerFailure::Error { message: detail },
            });
        }
        if self.canceled {
            return Err(AnswerFailure::Stopped);
        }
        match parse_merged(&self.text) {
            Some(body) => Ok(body),
            None => {
                let head: String = self.text.chars().take(200).collect();
                eprintln!(
                    "[doki] merge proposal answer has no marker (done {}, {} chars): {head}",
                    self.done,
                    self.text.chars().count()
                );
                // 끝 신호 없이 멈췄으면 답 형식 탓이 아니다 — AI 프로그램이 중간에 끝났다
                Err(if self.done {
                    AnswerFailure::Unreadable
                } else {
                    AnswerFailure::CutOff
                })
            }
        }
    }
}
