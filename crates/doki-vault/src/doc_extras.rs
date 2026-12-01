//! 문서 곁기능 — 북마크(`.obsidian/bookmarks.json`)·첨부(`attachments/`)·템플릿 목록(`templates/`)
//! (Electron 판 `bookmarks.ts`·`attachments.ts`·`note-templates.ts`). 문장은 만들지 않는다 — 실패는 종류로,
//! 시각·정렬은 부르는 쪽이 넘긴다. ui-hangul-ignore: 개발자 주석

use std::fs;
use std::io::Write;
use std::path::Path;

use serde::Serialize;
use serde_json::{Map, Value, json};
use specta::Type;

use crate::path::{is_vault_file, realpath_or_nearest, resolve_in_vault};

/// 문서 곁기능이 안 된 이유 — 문구는 화면이 사전으로 만든다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum DocExtraError {
    /// 보관함 밖·숨김 경로는 북마크하지 않는다
    BookmarkOnlyVault,
    /// 북마크 파일이 깨져 있어 덮어쓰지 않았다
    BookmarksUnreadable,
    AttachEmpty,
    AttachTooBig,
    /// `.base` 가 아니거나 보관함 밖 경로
    BaseInvalid,
    BaseMissing,
    /// 파일 시스템 오류 — 원문은 "자세히" 에 접는다
    Io {
        detail: String,
    },
}

fn io(err: &std::io::Error) -> DocExtraError {
    DocExtraError::Io {
        detail: err.to_string(),
    }
}

const BOOKMARKS: &str = ".obsidian/bookmarks.json";

/// 북마크 파일이 보관함 안에 있는가 — `.obsidian` 이 밖을 가리키는 심링크면 읽지도 쓰지도 않는다
fn bookmarks_inside(vault: &Path) -> bool {
    let Ok(root) = fs::canonicalize(vault) else {
        return false;
    };
    realpath_or_nearest(&vault.join(BOOKMARKS)).is_some_and(|real| real.starts_with(root))
}

/// 북마크 파일 — 없으면 빈 목록, 읽거나 알아볼 수 없으면 `None`(쓸 때 덮지 않는다)
fn read_bookmarks(vault: &Path) -> Option<Map<String, Value>> {
    if !bookmarks_inside(vault) {
        return None;
    }
    let full = vault.join(BOOKMARKS);
    if !full.exists() {
        return Some(Map::from_iter([("items".to_string(), json!([]))]));
    }
    let parsed: Value = serde_json::from_str(&fs::read_to_string(full).ok()?).ok()?;
    match parsed {
        Value::Object(map) if map.get("items").is_some_and(Value::is_array) => Some(map),
        _ => None,
    }
}

fn is_type(item: &Value, kind: &str) -> bool {
    item.get("type").and_then(Value::as_str) == Some(kind)
}

/// 그룹 안까지 훑은 파일 북마크의 경로 — 단 순서대로
fn file_paths(items: &[Value]) -> Vec<String> {
    let mut out = Vec::new();
    for item in items {
        if is_type(item, "file") {
            if let Some(path) = item.get("path").and_then(Value::as_str) {
                out.push(path.to_string());
            }
        } else if is_type(item, "group")
            && let Some(inner) = item.get("items").and_then(Value::as_array)
        {
            out.extend(file_paths(inner));
        }
    }
    out
}

/// 북마크한 문서 경로 — 파일이 없거나 깨졌으면 빈 목록
pub fn list_bookmarks(vault: &Path) -> Vec<String> {
    read_bookmarks(vault)
        .and_then(|map| {
            map.get("items")
                .and_then(Value::as_array)
                .map(|i| file_paths(i))
        })
        .unwrap_or_default()
}

/// 그 경로의 파일 북마크를 뗀다(그룹 안의 것도). 뗀 것이 있었는지를 함께 돌려준다
fn drop_file(items: &[Value], rel: &str) -> (Vec<Value>, bool) {
    let mut hit = false;
    let mut kept = Vec::with_capacity(items.len());
    for item in items {
        if is_type(item, "file") && item.get("path").and_then(Value::as_str) == Some(rel) {
            hit = true;
        } else if is_type(item, "group")
            && let Some(inner) = item.get("items").and_then(Value::as_array)
        {
            let (inner_kept, inner_hit) = drop_file(inner, rel);
            hit |= inner_hit;
            let mut group = item.clone();
            group["items"] = Value::Array(inner_kept);
            kept.push(group);
        } else {
            kept.push(item.clone());
        }
    }
    (kept, hit)
}

/// 없으면 맨 뒤에 달고, 있으면 뗀다(그룹 안의 것도). 바뀐 목록을 돌려준다.
/// `now_ms` 는 새 항목의 `ctime`. 다른 항목·다른 키는 그대로 두고, 깨진 파일은 덮지 않는다
pub fn toggle_bookmark(vault: &Path, rel: &str, now_ms: i64) -> Result<Vec<String>, DocExtraError> {
    // 보관함 밖·숨김 폴더를 가리키는 경로는 달지 않는다
    if resolve_in_vault(vault, rel).is_none() || !is_vault_file(rel) {
        return Err(DocExtraError::BookmarkOnlyVault);
    }
    let mut data = read_bookmarks(vault).ok_or(DocExtraError::BookmarksUnreadable)?;
    let current = data
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let (mut items, hit) = drop_file(&current, rel);
    if !hit {
        items = current;
        items.push(json!({ "type": "file", "ctime": now_ms, "path": rel }));
    }
    let paths = file_paths(&items);
    data.insert("items".to_string(), Value::Array(items));

    let dir = vault.join(".obsidian");
    fs::create_dir_all(&dir).map_err(|e| io(&e))?;
    // 반쯤 쓴 파일을 Obsidian 이 읽지 않게 옆에 쓰고 바꿔 끼운다
    let tmp = dir.join(format!("bookmarks.json.{}.tmp", std::process::id()));
    let mut text =
        serde_json::to_string_pretty(&Value::Object(data)).map_err(|e| DocExtraError::Io {
            detail: e.to_string(),
        })?;
    text.push('\n');
    fs::write(&tmp, text).map_err(|e| io(&e))?;
    fs::rename(&tmp, vault.join(BOOKMARKS)).map_err(|e| io(&e))?;
    Ok(paths)
}

pub const ATTACHMENTS_DIR: &str = "attachments";

/// 한 번에 받는 크기 — 그림 한 장이 이보다 크면 보관함이 무거워진다
pub const ATTACHMENT_MAX_BYTES: usize = 20 * 1024 * 1024;

/// Node `path.extname` — 마지막 `/` 뒤 이름에서, 맨 앞 점만 있으면 확장자가 아니다
fn ext_name(name: &str) -> &str {
    let base = name.rsplit('/').next().unwrap_or(name);
    match base.rfind('.') {
        Some(at) if at > 0 => &base[at..],
        _ => "",
    }
}

/// 경로 조각·제어 문자·링크 문법을 깨는 글자를 뺀다
fn safe_name(name: &str) -> String {
    let spaced: String = name
        .chars()
        .map(|c| {
            let breaks = matches!(
                c,
                '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '[' | ']' | '#' | '^'
            );
            if breaks || (c as u32) < 0x20 { ' ' } else { c }
        })
        .collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `image.png`·`image.jpg` — 클립보드 그림이 늘 붙는 이름
fn is_clipboard_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower
        .strip_prefix("image.")
        .is_some_and(|ext| !ext.is_empty() && ext.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// 붙여넣기·끌어 놓은 그림을 `attachments/` 에 둔다 — 돌려주는 것은 보관함 상대경로.
/// `stamp` = 붙인 지역 시각 `YYYYMMDDHHMMSS`(클립보드 그림 이름에 쓴다). 같은 이름이 있으면 번호를 붙이고 덮지 않는다
pub fn save_attachment(
    vault: &Path,
    name: &str,
    bytes: &[u8],
    stamp: &str,
) -> Result<String, DocExtraError> {
    if bytes.is_empty() {
        return Err(DocExtraError::AttachEmpty);
    }
    if bytes.len() > ATTACHMENT_MAX_BYTES {
        return Err(DocExtraError::AttachTooBig);
    }
    let ext = ext_name(name).to_lowercase();
    let cleaned = safe_name(name);
    let base = if is_clipboard_name(&cleaned) || cleaned.is_empty() || cleaned == ext {
        let pasted = if ext.is_empty() { ".png" } else { &ext };
        format!("Pasted image {stamp}{pasted}")
    } else {
        cleaned
    };
    let dir = vault.join(ATTACHMENTS_DIR);
    fs::create_dir_all(&dir).map_err(|e| io(&e))?;
    let suffix = ext_name(&base).to_string();
    let stem = base[..base.len() - suffix.len()].to_string();
    let mut chosen = base;
    let mut n = 1u32;
    while dir.join(&chosen).exists() {
        chosen = format!("{stem} {n}{suffix}");
        n += 1;
    }
    // create_new: 그 사이 같은 이름이 생겼으면 덮지 않고 실패한다
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dir.join(&chosen))
        .map_err(|e| io(&e))?;
    file.write_all(bytes).map_err(|e| io(&e))?;
    Ok(format!("{ATTACHMENTS_DIR}/{chosen}"))
}

pub const TEMPLATES_DIR: &str = "templates";

/// "템플릿 넣기" 한 줄 — `name` 은 확장자를 뺀 이름
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct TemplateEntry {
    pub rel: String,
    pub name: String,
}

/// `templates/` 바로 아래 마크다운 — 이름순(정렬은 부르는 쪽이 준다). 폴더가 없으면 빈 목록
pub fn list_templates(
    vault: &Path,
    compare: impl Fn(&str, &str) -> std::cmp::Ordering,
) -> Vec<TemplateEntry> {
    let Ok(entries) = fs::read_dir(vault.join(TEMPLATES_DIR)) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.to_lowercase().ends_with(".md"))
        .collect();
    names.sort_by(|a, b| compare(a, b));
    names
        .into_iter()
        .map(|name| TemplateEntry {
            rel: format!("{TEMPLATES_DIR}/{name}"),
            name: name[..name.len() - 3].to_string(),
        })
        .collect()
}
