//! 위키 문서 파싱 — 맨 위 속성(YAML)·제목·`[[링크]]`(Electron 판 `src/shared/wiki/parse.ts`).
//! 링크는 코드 펜스·인라인 코드 밖만, 속성 블록 안의 `[[이름]]` 은 링크가 아니다. 비교는 NFC 로 맞춘다.
//! ui-hangul-ignore: 개발자 주석

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Number, Value};
use specta::Type;
use unicode_normalization::UnicodeNormalization;
use yaml_rust2::parser::{Event, EventReceiver, Parser};
use yaml_rust2::{Yaml, YamlLoader};

static FRONTMATTER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^---\r?\n((?s:.*?))\r?\n---(?:\r?\n|$)").expect("frontmatter pattern")
});
/// `[[target(#heading)?(|alias)?]]` — 표 안의 `\|` 도 별칭 구분으로 인정한다
pub static WIKILINK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\[\[([^\[|#]+)(?:#([^\[|]*))?(?:\\?\|([^\[\]]*))?\]\]").expect("wikilink pattern")
});
static FENCE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)```.*?```|~~~.*?~~~").expect("fence pattern"));
static INLINE_CODE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"`[^`\n]*`").expect("inline code pattern"));
static HEADING_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?mR)^#\s+(.+?)\s*$").expect("heading pattern"));

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WikiLink {
    pub target: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub heading: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub alias: Option<String>,
    /// 원문 1-based 줄 번호 — 점검이 끊긴 링크를 지목한다
    #[serde(skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub line: Option<u32>,
    /// 위키 페이지는 아니지만 보관함에 있는 파일로 이어진다(`[[projects/x/README]]`) — 목록을 만드는 쪽이 단다
    #[serde(skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub vault_file: Option<bool>,
}

/// 맨 위 속성 블록이 왜 안 읽혔나 — 문구는 화면이 사전으로(이름: 값 모양 아님) 또는 YAML 원문 오류
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum FrontmatterError {
    NotMap,
    Invalid { message: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WikiPage {
    pub rel: String,
    pub slug: String,
    pub title: String,
    /// 맨 위 속성 — YAML 값 그대로(JSON). specta 가 serde_json::Value 의 i64 를 거부해 TS 쪽은 unknown 으로 적는다
    #[specta(type = Option<std::collections::HashMap<String, specta_typescript::Unknown>>)]
    pub frontmatter: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub frontmatter_error: Option<FrontmatterError>,
    pub body: String,
    pub links: Vec<WikiLink>,
}

fn nfc(text: &str) -> String {
    text.nfc().collect()
}

/// 맨 위 속성 블록 길이(바이트) — 본문은 이 뒤부터다. 없으면 0
pub fn frontmatter_length(text: &str) -> usize {
    FRONTMATTER_RE.find(text).map_or(0, |m| m.len())
}

/// 코드 안을 NUL 로 가린다 — 줄 바꿈은 남겨 링크 줄 번호가 코드 블록 뒤에서도 맞게
fn mask<'a>(text: &'a str, re: &Regex) -> Cow<'a, str> {
    re.replace_all(text, |caps: &regex::Captures<'_>| {
        caps[0]
            .chars()
            .map(|c| if c == '\n' { '\n' } else { '\0' })
            .collect::<String>()
    })
}

fn extract_links(text: &str) -> Vec<WikiLink> {
    // 링크가 없는 글은 코드를 가릴 것도 없다
    if !text.contains("[[") {
        return Vec::new();
    }
    let fenced = mask(text, &FENCE_RE);
    let masked = mask(&fenced, &INLINE_CODE_RE);
    let mut line = 1u32;
    let mut counted = 0usize;
    WIKILINK_RE
        .captures_iter(&masked)
        .map(|caps| {
            let at = caps.get(0).map_or(0, |m| m.start());
            line += u32::try_from(masked[counted..at].matches('\n').count()).unwrap_or(u32::MAX);
            counted = at;
            let target = caps[1].trim();
            // 표 안 이스케이프 `\|` 의 `\` 가 target 꼬리에 붙지 않게
            let target = target.strip_suffix('\\').unwrap_or(target);
            WikiLink {
                target: nfc(target),
                heading: caps.get(2).map(|m| nfc(m.as_str().trim())),
                alias: caps.get(3).map(|m| nfc(m.as_str().trim())),
                line: Some(line),
                vault_file: None,
            }
        })
        .collect()
}

/// JS 숫자처럼 — 소수점 없는 값은 정수로
fn number(raw: f64) -> Value {
    if raw.is_finite() && raw.fract() == 0.0 && raw.abs() < 9.0e15 {
        #[allow(clippy::cast_possible_truncation)] // 위에서 정수·범위를 확인했다
        return Value::Number(Number::from(raw as i64));
    }
    Number::from_f64(raw).map_or(Value::Null, Value::Number)
}

/// JS `String(n)` 과 같은 실수 글자 — 정수는 소수점 없이, 1e21 이상·1e-6 미만은 지수(`1e+21`)
pub(crate) fn js_float(n: f64) -> String {
    if n.is_nan() {
        return "NaN".into();
    }
    if n.is_infinite() {
        return if n > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    let abs = n.abs();
    if abs != 0.0 && !(1e-6..1e21).contains(&abs) {
        let text = format!("{n:e}");
        return match text.split_once('e') {
            Some((mantissa, exp)) if !exp.starts_with('-') => format!("{mantissa}e+{exp}"),
            _ => text,
        };
    }
    // Display 는 지수 없이 가장 짧은 글자 — 0.0·-0.0 은 JS 처럼 "0"
    if n == 0.0 { "0".into() } else { n.to_string() }
}

fn key_of(key: &Yaml) -> String {
    match key {
        Yaml::String(s) => s.clone(),
        // 옛 판(npm yaml)은 키를 JS 값으로 읽은 뒤 글자로 바꿨다 — `1.0` → "1", 빈 키(~) → ""
        Yaml::Real(s) => s.parse::<f64>().map_or_else(|_| s.clone(), js_float),
        Yaml::Integer(i) => i.to_string(),
        Yaml::Boolean(b) => b.to_string(),
        Yaml::Null => String::new(),
        other => format!("{other:?}"),
    }
}

fn to_json(yaml: &Yaml) -> Value {
    match yaml {
        Yaml::String(s) => Value::String(s.clone()),
        Yaml::Integer(i) => Value::Number(Number::from(*i)),
        Yaml::Real(s) => s.parse::<f64>().map_or(Value::Null, number),
        Yaml::Boolean(b) => Value::Bool(*b),
        Yaml::Array(items) => Value::Array(items.iter().map(to_json).collect()),
        Yaml::Hash(hash) => {
            Value::Object(hash.iter().map(|(k, v)| (key_of(k), to_json(v))).collect())
        }
        Yaml::Null | Yaml::Alias(_) | Yaml::BadValue => Value::Null,
    }
}

/// 별칭 펼침 상한 — 옛 판 npm yaml 의 maxAliasCount(100) 처럼, 별칭을 겹겹이 펼쳐 노드가 폭증하는 블록을 거절한다
const MAX_ALIASES: usize = 100;
const MAX_EXPANDED_NODES: usize = 10_000;

/// 불러오기 전에 이벤트만 훑어 별칭 수·펼친 노드 수를 센다(펼치지 않으니 입력 길이에 비례)
#[derive(Default)]
struct AliasBudget {
    sizes: std::collections::HashMap<usize, usize>,
    open: Vec<(usize, usize)>,
    nodes: usize,
    aliases: usize,
}

impl EventReceiver for AliasBudget {
    fn on_event(&mut self, ev: Event) {
        match ev {
            Event::Scalar(_, _, anchor, _) => {
                self.nodes = self.nodes.saturating_add(1);
                if anchor > 0 {
                    self.sizes.insert(anchor, 1);
                }
            }
            Event::SequenceStart(anchor, _) | Event::MappingStart(anchor, _) => {
                self.open.push((anchor, self.nodes));
                self.nodes = self.nodes.saturating_add(1);
            }
            Event::SequenceEnd | Event::MappingEnd => {
                if let Some((anchor, start)) = self.open.pop()
                    && anchor > 0
                {
                    self.sizes.insert(anchor, self.nodes.saturating_sub(start));
                }
            }
            Event::Alias(id) => {
                self.aliases += 1;
                let size = self.sizes.get(&id).copied().unwrap_or(1);
                self.nodes = self.nodes.saturating_add(size);
            }
            _ => {}
        }
    }
}

fn alias_bomb(src: &str) -> bool {
    let mut budget = AliasBudget::default();
    // 문법 오류는 아래 본 불러오기가 그 문구로 알린다
    let _ = Parser::new_from_str(src).load(&mut budget, true);
    budget.aliases > MAX_ALIASES || budget.nodes > MAX_EXPANDED_NODES
}

/// YAML 한 문서 — 별칭 폭증·여러 문서는 오류(문구), 빈 글은 None. 속성 블록과 병합 전 검증이 같이 쓴다
pub fn load_yaml(src: &str) -> Result<Option<Yaml>, String> {
    if alias_bomb(src) {
        return Err("Excessive alias count indicates a resource exhaustion attack".into());
    }
    let docs = YamlLoader::load_from_str(src).map_err(|err| err.to_string())?;
    if docs.len() > 1 {
        return Err("Source contains multiple documents".into());
    }
    Ok(docs.into_iter().next())
}

fn parse_frontmatter(src: &str) -> Result<Map<String, Value>, FrontmatterError> {
    let doc = load_yaml(src).map_err(|message| FrontmatterError::Invalid { message })?;
    match doc.map(|doc| to_json(&doc)) {
        Some(Value::Object(map)) => Ok(map),
        _ => Err(FrontmatterError::NotMap),
    }
}

fn extract_title(frontmatter: Option<&Map<String, Value>>, body: &str, slug: &str) -> String {
    if let Some(Value::String(title)) = frontmatter.and_then(|fm| fm.get("title"))
        && !title.trim().is_empty()
    {
        return title.trim().to_string();
    }
    if let Some(caps) = HEADING_RE.captures(body) {
        return caps[1].to_string();
    }
    slug.rsplit('/').next().unwrap_or(slug).to_string()
}

/// 링크를 찾는 원문 — 속성 블록은 줄 수만 남기고 비운다(점검이 엉뚱한 줄을 지목하지 않게)
fn link_source(text: &str, block: Option<&str>) -> String {
    match block {
        Some(block) => format!(
            "{}{}",
            "\n".repeat(block.split('\n').count() - 1),
            &text[block.len()..]
        ),
        None => text.to_string(),
    }
}

pub fn parse_wiki_page(rel: &str, text: &str) -> WikiPage {
    let unprefixed = rel.strip_prefix("wiki/").unwrap_or(rel);
    let slug = unprefixed
        .strip_suffix(".md")
        .unwrap_or(unprefixed)
        .to_string();
    let mut frontmatter = None;
    let mut frontmatter_error = None;
    let mut body = text;
    let mut block = None;
    if let Some(caps) = FRONTMATTER_RE.captures(text) {
        let whole = caps.get(0).map_or("", |m| m.as_str());
        match parse_frontmatter(&caps[1]) {
            Ok(map) => {
                frontmatter = Some(map);
                body = &text[whole.len()..];
                block = Some(whole);
            }
            Err(err) => frontmatter_error = Some(err),
        }
    }
    let title = extract_title(frontmatter.as_ref(), body, &slug);
    let links = extract_links(&link_source(text, block));
    WikiPage {
        rel: rel.to_string(),
        slug,
        title,
        frontmatter,
        frontmatter_error,
        body: body.to_string(),
        links,
    }
}

/// 링크 해석용 최소 정보
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageRef {
    pub rel: String,
    pub slug: String,
}

/// Obsidian 규칙: 경로형은 경로 일치, 아니면 basename 일치. 겹치면 가장 짧은 경로. 비교는 NFC·소문자.
/// 조회표를 한 번 만들고 링크마다 O(1)
pub struct LinkResolver {
    by_slug: std::collections::HashMap<String, PageRef>,
    by_base: std::collections::HashMap<String, PageRef>,
}

fn keep_shortest(
    map: &mut std::collections::HashMap<String, PageRef>,
    key: String,
    page: &PageRef,
) {
    let shorter = map
        .get(&key)
        .is_none_or(|prev| page.rel.encode_utf16().count() < prev.rel.encode_utf16().count());
    if shorter {
        map.insert(key, page.clone());
    }
}

fn base_of(slug: &str) -> &str {
    slug.rsplit('/').next().unwrap_or(slug)
}

impl LinkResolver {
    pub fn new(index: &[PageRef]) -> Self {
        let mut by_slug = std::collections::HashMap::new();
        let mut by_base = std::collections::HashMap::new();
        for page in index {
            let slug = nfc(&page.slug).to_lowercase();
            keep_shortest(&mut by_base, base_of(&slug).to_string(), page);
            keep_shortest(&mut by_slug, slug, page);
        }
        Self { by_slug, by_base }
    }

    /// 링크가 가리키는 위키 페이지 rel — 없으면 None
    pub fn resolve(&self, target: &str) -> Option<&str> {
        let lowered = nfc(target).to_lowercase();
        // `.MD` 도 떼야 한다 — 떼기 전에 낮춘다
        let wanted = lowered.strip_suffix(".md").unwrap_or(&lowered);
        self.by_slug
            .get(wanted)
            .or_else(|| self.by_base.get(base_of(wanted)))
            .map(|page| page.rel.as_str())
    }
}
