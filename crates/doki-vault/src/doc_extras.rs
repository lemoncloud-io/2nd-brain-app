//! 문서 곁기능 — 첨부(`attachments/`)·템플릿 목록(`templates/`)
//! (Electron 판 `attachments.ts`·`note-templates.ts`). 문장은 만들지 않는다 — 실패는 종류로,
//! 시각·정렬은 부르는 쪽이 넘긴다. ui-hangul-ignore: 개발자 주석

use std::fs;
use std::io::Write;
use std::path::Path;

use serde::Serialize;
use specta::Type;

/// 문서 곁기능이 안 된 이유 — 문구는 화면이 사전으로 만든다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum DocExtraError {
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
