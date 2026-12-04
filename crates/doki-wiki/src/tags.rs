//! 태그 — 맨 위 속성의 `tags` 와 본문의 `#태그`(Obsidian 규칙, Electron 판 `src/shared/wiki/tags.ts`).
//! 코드 안의 `#`·제목 줄·숫자만 있는 `#123` 은 태그가 아니다. 대소문자는 가리지 않는다. ui-hangul-ignore: 개발자 주석

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Value};
use specta::Type;

static INLINE_TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(^|[\s(（,，])#([\p{L}\p{N}_\-/]*[\p{L}_\-/][\p{L}\p{N}_\-/]*)")
        .expect("tag pattern")
});
static FENCE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)```.*?```|~~~.*?~~~").expect("fence pattern"));
static INLINE_CODE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"`[^`\n]*`").expect("inline code pattern"));
static FM_SPLIT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[,\s]+").expect("split pattern"));
static QUERY_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(^|\s)#([^\s#]+)").expect("query tag pattern"));
static TRAILING_PUNCT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}_/-]+$").expect("punct pattern"));

fn clean(tag: &str) -> String {
    let tag = tag.trim();
    let tag = tag.strip_prefix('#').unwrap_or(tag);
    tag.trim_end_matches('/').to_string()
}

/// JS `String(n)` 과 같은 숫자 글자
pub(crate) fn js_number(n: &serde_json::Number) -> String {
    n.as_i64()
        .map(|i| i.to_string())
        .or_else(|| n.as_u64().map(|u| u.to_string()))
        .unwrap_or_else(|| n.to_string())
}

fn frontmatter_tags(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|v| match v {
                Value::String(s) => Some(clean(s)),
                Value::Number(n) => Some(clean(&js_number(n))),
                _ => None,
            })
            .collect(),
        Some(Value::String(s)) => FM_SPLIT_RE.split(s).map(clean).collect(),
        _ => Vec::new(),
    }
}

/// 본문의 `#태그` — 펜스·인라인 코드는 지우고 찾는다
pub fn inline_tags(body: &str) -> Vec<String> {
    // 바로 뒤에 글자가 오는 `#` 이 없으면(제목 줄뿐이면) 찾을 것이 없다 — 코드를 지운 자리는 공백이라 새로 생기지도 않는다
    let tag_like = body.match_indices('#').any(|(at, _)| {
        body[at + 1..]
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/'))
    });
    if !tag_like {
        return Vec::new();
    }
    let masked = FENCE_RE.replace_all(body, " ");
    let masked = INLINE_CODE_RE.replace_all(&masked, " ");
    INLINE_TAG_RE
        .captures_iter(&masked)
        .map(|caps| clean(&caps[2]))
        .collect()
}

/// 문서 하나의 태그 — 처음 나온 모양으로, 같은 태그(대소문자 무시)는 한 번만
pub fn page_tags(frontmatter: Option<&Map<String, Value>>, body: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let all = frontmatter_tags(frontmatter.and_then(|fm| fm.get("tags")))
        .into_iter()
        .chain(inline_tags(body));
    for tag in all {
        if tag.is_empty() {
            continue;
        }
        if seen.insert(tag.to_lowercase()) {
            out.push(tag);
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct TagEntry {
    pub tag: String,
    pub count: u32,
    pub rels: Vec<String>,
}

/// 보관함 전체 태그 표 — 많이 쓴 순, 같으면 이름 순
pub fn tag_index<'a>(pages: impl IntoIterator<Item = (&'a str, &'a [String])>) -> Vec<TagEntry> {
    let mut order: Vec<String> = Vec::new();
    let mut by_key: std::collections::HashMap<String, TagEntry> = std::collections::HashMap::new();
    for (rel, tags) in pages {
        for tag in tags {
            let key = tag.to_lowercase();
            let entry = by_key.entry(key.clone()).or_insert_with(|| {
                order.push(key);
                TagEntry {
                    tag: tag.clone(),
                    count: 0,
                    rels: Vec::new(),
                }
            });
            entry.count += 1;
            entry.rels.push(rel.to_string());
        }
    }
    let mut out: Vec<TagEntry> = order
        .into_iter()
        .filter_map(|k| by_key.remove(&k))
        .collect();
    let collator = crate::collate::Collator::new();
    out.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| collator.cmp(&a.tag, &b.tag))
    });
    out
}

/// 검색어에서 `#태그` 를 떼어 낸다 — 남은 글은 검색어다
pub fn split_tag_query(query: &str) -> (Vec<String>, String) {
    let mut tags = Vec::new();
    let rest = QUERY_TAG_RE.replace_all(query, |caps: &regex::Captures<'_>| {
        // 끝의 문장부호는 태그가 아니다(`#회의!` → `회의`)
        let tag = clean(&caps[2]).to_lowercase();
        tags.push(TRAILING_PUNCT_RE.replace(&tag, "").into_owned());
        caps[1].to_string()
    });
    let rest = rest.trim().to_string();
    tags.retain(|t| !t.is_empty());
    (tags, rest)
}

/// 문서가 태그를 갖는가 — `#a` 는 `#a/b` 도 품는다
pub fn has_tag(tags: &[String], wanted: &str) -> bool {
    let want = wanted.to_lowercase();
    tags.iter().any(|tag| {
        let key = tag.to_lowercase();
        key == want || key.starts_with(&format!("{want}/"))
    })
}
