//! 속성 블록 모양 점검 — 어떤 YAML 파서도 받을 수 없는 모양(탭 들여쓰기·같은 키 두 번·값 밑의 목록 항목·닫히지 않은 블록)과
//! next_action 모양(원본 `scan_frontmatter`·`scan_next_action`). 줄 단위 판정이라 원본 정규식을 손으로 옮겼다
//! (Rust regex 에 둘러보기가 없다). ui-hangul-ignore: 개발자 주석

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;
use yaml_rust2::Yaml;

const FM_FENCE: &str = "---";
const NEXT_ACTION_MAX_BYTES: usize = 300;
const NA_DOC: &str = "docs/project-next-action.md";

static FM_BLOCK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[|>][+-]?\d*$").expect("block scalar pattern"));

/// 맨 앞 `---\n` 뒤 닫는 줄(`---`·`...`)의 위치 — 없으면 None
fn closing(lines: &[&str]) -> Option<usize> {
    (1..lines.len()).find(|&i| {
        let t = lines[i].trim_end();
        t == FM_FENCE || t == "..."
    })
}

/// `^(\s*)(?![\s#-])([^:]+?):(?:\s+(.*))?\s*$` — 키와 값
fn key_value(line: &str) -> Option<(&str, &str)> {
    let rest = line.trim_start();
    if rest.starts_with(['#', '-']) || rest.is_empty() {
        return None;
    }
    let colon = rest.find(':')?;
    let key = &rest[..colon];
    let after = &rest[colon + 1..];
    if key.is_empty() {
        return None;
    }
    if after.is_empty() || after.starts_with(char::is_whitespace) {
        Some((key, after))
    } else {
        None
    }
}

/// `^(\s*)-(?:\s+(.*))?\s*$` — 목록 항목과 같은 줄 값
fn sequence_item(line: &str) -> Option<&str> {
    let rest = line.trim_start().strip_prefix('-')?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then_some(rest)
}

/// 따옴표 스칼라가 같은 줄에서 열리고 닫히는가(따옴표 없으면 참)
fn closes_quote(value: &str) -> bool {
    let Some(first) = value.chars().next().filter(|c| *c == '"' || *c == '\'') else {
        return true;
    };
    let rest = &value[1..];
    if first == '\'' {
        return rest.trim_end().ends_with('\'');
    }
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '"' => return true,
            _ => {}
        }
    }
    false
}

fn py_type_name(value: &Yaml) -> &'static str {
    match value {
        Yaml::Array(_) => "list",
        Yaml::String(_) => "str",
        Yaml::Boolean(_) => "bool",
        Yaml::Integer(_) => "int",
        Yaml::Real(_) => "float",
        _ => "object",
    }
}

/// 어떤 YAML 파서도 받을 수 없는 속성 블록 모양을 알린다. 구조 결함이 없을 때만 전체 파싱을 얹는다
pub fn scan_frontmatter(text: &str, rel: &str) -> Vec<String> {
    if !text.starts_with("---\n") {
        return Vec::new();
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let Some(end) = closing(&lines) else {
        return vec![format!(
            "{rel}: unterminated frontmatter (no closing `---`)"
        )];
    };
    let mut defects = Vec::new();
    let mut scopes: Vec<(usize, HashSet<String>)> = Vec::new();
    let mut last_key: Option<(usize, String)> = None;
    let mut block_indent: Option<usize> = None;
    let mut open_quote: Option<char> = None;
    for (offset, line) in lines.iter().enumerate().take(end).skip(1) {
        let lineno = offset + 1;
        if let Some(quote) = open_quote {
            if line.contains(quote) {
                open_quote = None;
            }
            continue;
        }
        if line.trim().is_empty() {
            continue;
        }
        let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
        if line[..indent].contains('\t') {
            defects.push(format!(
                "{rel}:{lineno} tab used for indentation (YAML forbids tabs)"
            ));
            continue;
        }
        if let Some(block) = block_indent {
            if indent > block {
                continue;
            }
            block_indent = None;
        }
        if line.trim_start().starts_with('#') {
            continue;
        }
        if let Some(item) = sequence_item(line) {
            if let Some((key_indent, key)) = &last_key
                && indent > *key_indent
            {
                defects.push(format!(
                    "{rel}:{lineno} sequence item is indented under `{key}:`, which already has a scalar value — a merge conflict resolved by keeping both sides leaves exactly this shape"
                ));
            }
            while scopes.last().is_some_and(|s| s.0 > indent) {
                scopes.pop();
            }
            // 항목마다 매핑 스코프가 새로 열린다 — `- name:` 은 항목 사이에서 반복돼도 된다
            let mut keys = HashSet::new();
            let inline = item.trim();
            if let Some(key) = inline.strip_suffix(':') {
                keys.insert(key.trim().to_string());
            }
            scopes.push((indent + 1, keys));
            last_key = None;
            continue;
        }
        let Some((key, value)) = key_value(line) else {
            continue;
        };
        let key = key.trim().to_string();
        let value = value.trim();
        while scopes.last().is_some_and(|s| s.0 > indent) {
            scopes.pop();
        }
        if scopes.last().is_none_or(|s| s.0 < indent) {
            scopes.push((indent, HashSet::new()));
        }
        let scope = &mut scopes.last_mut().expect("scope just pushed").1;
        if scope.contains(&key) {
            defects.push(format!(
                "{rel}:{lineno} duplicate key `{key}` at the same level — the later value silently wins, or the block fails to parse"
            ));
        }
        scope.insert(key.clone());
        if FM_BLOCK_RE.is_match(value) {
            block_indent = Some(indent);
            last_key = None;
        } else if value.is_empty() {
            last_key = None;
        } else if !closes_quote(value) {
            open_quote = value.chars().next();
            last_key = None;
        } else {
            last_key = Some((indent, key));
        }
    }
    if !defects.is_empty() {
        return defects;
    }
    match doki_wiki::load_yaml(&lines[1..end].join("\n")) {
        Err(detail) => vec![format!(
            "{rel}: frontmatter is not valid YAML — {}",
            detail.replace('\n', " ").trim()
        )],
        Ok(Some(Yaml::Hash(_) | Yaml::Null) | None) => Vec::new(),
        Ok(Some(other)) => vec![format!(
            "{rel}: frontmatter must be a mapping, got {}",
            py_type_name(&other)
        )],
    }
}

/// 따옴표 한 겹을 벗긴다 — 상한은 문법이 아니라 글을 잰다
fn unquote(value: &str) -> &str {
    let bytes = value.as_bytes();
    if value.len() >= 2
        && bytes[0] == bytes[value.len() - 1]
        && (bytes[0] == b'"' || bytes[0] == b'\'')
    {
        &value[1..value.len() - 1]
    } else {
        value
    }
}

fn item_defects(rel: &str, lineno: usize, place: &str, text: &str) -> Vec<String> {
    let mut defects = Vec::new();
    if text.len() > NEXT_ACTION_MAX_BYTES {
        defects.push(format!(
            "{rel}:{lineno} next_action {place} is {} bytes (max {NEXT_ACTION_MAX_BYTES}) — one action per item, detail in the body ({NA_DOC})",
            text.len()
        ));
    }
    if text.contains(';') {
        defects.push(format!(
            "{rel}:{lineno} next_action {place} uses ';' to join clauses — each clause is its own sequence item ({NA_DOC})"
        ));
    }
    defects
}

/// `^next_action:(?:[ \t]+(.*?))?[ \t]*$`(s) — 같은 줄 값
fn next_action_key(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("next_action:")?;
    if rest.is_empty() || rest.starts_with([' ', '\t']) {
        Some(rest.trim_matches([' ', '\t']))
    } else {
        None
    }
}

/// `^[ \t]+-[ \t]+(.*?)[ \t]*$`(s) — 블록 목록 한 줄
fn next_action_item(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches([' ', '\t']);
    if rest.len() == line.len() {
        return None;
    }
    let rest = rest.strip_prefix('-')?;
    let value = rest.trim_start_matches([' ', '\t']);
    if value.len() == rest.len() {
        return None;
    }
    Some(value.trim_end_matches([' ', '\t']))
}

/// 한 문자열에 할 일을 여럿 담은 `next_action` 을 알린다. 인용 스칼라 하나 또는 한 줄에 한 건인 블록 목록만 받는다
pub fn scan_next_action(text: &str, rel: &str) -> Vec<String> {
    if !text.starts_with("---\n") {
        return Vec::new();
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let Some(end) = closing(&lines) else {
        return Vec::new();
    };
    let Some((key_at, value)) =
        (1..end).find_map(|i| next_action_key(lines[i]).map(|v| (i, v.trim())))
    else {
        return Vec::new();
    };
    let lineno = key_at + 1;
    if !value.is_empty() {
        if value.starts_with('[') {
            if value.replace(' ', "") == "[]" {
                return Vec::new();
            }
            return vec![format!(
                "{rel}:{lineno} next_action must be a quoted scalar or a block sequence, not an inline flow sequence — one item per line ({NA_DOC})"
            )];
        }
        if FM_BLOCK_RE.is_match(value) {
            return vec![format!(
                "{rel}:{lineno} next_action must be a quoted scalar or a block sequence, not a block scalar — a value with line breaks is unreadable in the base table cell ({NA_DOC})"
            )];
        }
        return item_defects(rel, lineno, "scalar", unquote(value));
    }
    let mut defects = Vec::new();
    let mut item_no = 0;
    for (offset, line) in lines.iter().enumerate().take(end).skip(key_at + 1) {
        if line.trim().is_empty() {
            continue;
        }
        // 0열 키가 목록을 끝낸다. 그 밖의 모양은 판정하지 않는다
        let Some(item) = next_action_item(line) else {
            break;
        };
        item_no += 1;
        defects.extend(item_defects(
            rel,
            offset + 1,
            &format!("item {item_no}"),
            unquote(item),
        ));
    }
    defects
}
