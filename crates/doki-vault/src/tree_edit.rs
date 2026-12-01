//! 파일 트리 편집 — 새 노트·새 폴더·이름 바꾸기·옮기기(Electron 판 `tree-actions.ts`). 커밋하지 않는다 —
//! 추적 중인 문서가 바뀐 것은 팀 변경을 받기 전 `save:` 커밋이 담는다. 지우기(휴지통)는 앱이 OS 휴지통으로 보내고
//! 여기는 지워도 되는 항목인지만 가린다([`movable_entry`]). 문장은 만들지 않는다 — 실패는 종류로, 기본 이름은 인자로 받는다.
//! ui-hangul-ignore: 개발자 주석

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Serialize;
use specta::Type;

use crate::file_types::{FileKind, file_kind};
use crate::path::{is_vault_file, resolve_in_vault};

/// 트리 편집이 안 된 이유 — 문구는 화면이 사전(`vaultMain`)으로 만든다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum TreeEditError {
    /// 경로 문자·맨 앞 점·빈 이름
    NameRule,
    /// 같은 자리에 같은 이름이 이미 있다
    NameTaken {
        name: String,
    },
    /// 그 폴더에는 노트를 만들 수 없다(보관함 밖·숨김·없는 폴더)
    NoNoteHere,
    NoFolderHere,
    /// 보관함 파일이 아니다(보관함 밖·숨김)
    EntryInvalid,
    EntryMissing,
    /// `raw/` 는 덧붙이기만 한다
    RawLocked,
    /// 보관함 뼈대(맨 위 폴더)
    TopLocked,
    /// 보관함 계약 파일
    RulesLocked,
    NoMoveIntoRaw,
    NoMoveThere,
    NoMoveIntoSelf,
    /// 옮길 폴더에 같은 이름이 이미 있다
    MoveTaken {
        name: String,
    },
    /// 파일 시스템 오류 — 원문은 "자세히" 에 접는다
    Io {
        detail: String,
    },
}

fn io(err: &std::io::Error) -> TreeEditError {
    TreeEditError::Io {
        detail: err.to_string(),
    }
}

/// 만들 자리 — 보관함 맨 위(`""`) 또는 숨김 밖의 있는 폴더
fn folder_in(vault: &Path, folder: &str) -> Option<PathBuf> {
    if folder.is_empty() {
        return Some(vault.to_path_buf());
    }
    if !is_vault_file(folder) {
        return None;
    }
    let full = resolve_in_vault(vault, folder)?;
    full.is_dir().then_some(full)
}

fn free_name(dir: &Path, stem: &str, ext: &str) -> String {
    let mut n = 1u32;
    loop {
        let name = if n == 1 {
            format!("{stem}{ext}")
        } else {
            format!("{stem} {n}{ext}")
        };
        if !dir.join(&name).exists() {
            return name;
        }
        n += 1;
    }
}

fn rel_of(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_string()
    } else {
        format!("{folder}/{name}")
    }
}

/// 사람이 친 이름의 공통 규칙 — 경로 문자·숨김·빈 이름은 거절. 이름 바꾸기와 같은 잣대다
fn valid_name(typed: &str) -> Option<&str> {
    let name = typed.trim();
    if name.is_empty() || name.starts_with('.') {
        return None;
    }
    if name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
        return None;
    }
    Some(name)
}

/// 빈 파일로 만들어도 말이 되는 형식 — 글자로 채우는 것들만이다. 그림·소리·영상·PDF 는 0바이트로 만들면
/// 열자마자 깨진 미리보기가 되고, `.base`·`.canvas` 도 빈 파일은 제 리더가 못 읽는다
fn writable(name: &str) -> bool {
    matches!(
        file_kind(name),
        FileKind::Markdown | FileKind::Text | FileKind::Json | FileKind::Html
    )
}

/// 친 이름의 확장자 — 글로 채우는 형식을 쳤으면 그대로, 아니면 노트로 본다(`회의 2026.09.21` 의 `.21` 을 형식으로 받지 않는다)
fn with_note_ext(name: &str) -> String {
    if writable(name) {
        name.to_string()
    } else {
        format!("{name}.md")
    }
}

/// Node `path.extname` — 맨 앞 점만 있으면 확장자가 아니다
fn ext_name(name: &str) -> &str {
    match name.rfind('.') {
        Some(at) if at > 0 => &name[at..],
        _ => "",
    }
}

/// 만들 이름 — 트리가 이름을 받아 왔으면 그대로(겹치면 거절), 아니면 기본 이름에 번호를 붙인다
fn name_to_make(
    dir: &Path,
    typed: Option<&str>,
    stem: &str,
    ext: &str,
    fix_ext: fn(&str) -> String,
) -> Result<String, TreeEditError> {
    let Some(typed) = typed else {
        return Ok(free_name(dir, stem, ext));
    };
    let valid = valid_name(typed).ok_or(TreeEditError::NameRule)?;
    let name = fix_ext(valid);
    if dir.join(&name).exists() {
        return Err(TreeEditError::NameTaken { name });
    }
    Ok(name)
}

/// 빈 노트를 만든다 — 돌려주는 것은 보관함 상대경로. `untitled` 는 이름을 안 받았을 때의 기본 이름(사전 값)
pub fn create_note(
    vault: &Path,
    folder: &str,
    typed: Option<&str>,
    untitled: &str,
) -> Result<String, TreeEditError> {
    let dir = folder_in(vault, folder).ok_or(TreeEditError::NoNoteHere)?;
    let name = name_to_make(&dir, typed, untitled, ".md", with_note_ext)?;
    // create_new: 그 사이 같은 이름이 생겼으면 덮지 않고 실패한다
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dir.join(&name))
        .map_err(|e| io(&e))?;
    Ok(rel_of(folder, &name))
}

pub fn create_folder(
    vault: &Path,
    parent: &str,
    typed: Option<&str>,
    new_folder: &str,
) -> Result<String, TreeEditError> {
    let dir = folder_in(vault, parent).ok_or(TreeEditError::NoFolderHere)?;
    let name = name_to_make(&dir, typed, new_folder, "", |n| n.to_string())?;
    fs::create_dir(dir.join(&name)).map_err(|e| io(&e))?;
    Ok(rel_of(parent, &name))
}

/// 사람이 옮기거나 지울 수 없는 계약 파일 — 이게 사라지면 위키화·Obsidian·다른 도구가 보관함을 못 읽는다
const CONTRACT_FILES: &[&str] = &["VAULT_RULES.md", "AGENTS.md", "CLAUDE.md"];

/// 옮기기·이름 바꾸기·지우기 대상 — 보관함 안의 있는 항목이고 보호 자리(뼈대 폴더·`raw/`·계약 파일)가 아니면 절대경로
pub fn movable_entry(vault: &Path, rel: &str) -> Result<PathBuf, TreeEditError> {
    if !is_vault_file(rel) {
        return Err(TreeEditError::EntryInvalid);
    }
    let full = resolve_in_vault(vault, rel)
        .filter(|f| f.exists())
        .ok_or(TreeEditError::EntryMissing)?;
    let top = !rel.contains('/');
    if rel == "raw" || rel.starts_with("raw/") {
        return Err(TreeEditError::RawLocked);
    }
    if top && full.is_dir() {
        return Err(TreeEditError::TopLocked);
    }
    if top && CONTRACT_FILES.contains(&rel) {
        return Err(TreeEditError::RulesLocked);
    }
    Ok(full)
}

/// 사람이 친 새 이름 — `as_typed` 면 친 그대로(폴더, 또는 화면이 확장자까지 보여 준 채 받은 이름).
/// 아니면 화면이 보여 준 것은 확장자를 뗀 이름이므로 원래 확장자를 도로 붙인다
fn clean_name(typed: &str, old_name: &str, as_typed: bool) -> Option<String> {
    let name = valid_name(typed)?;
    if as_typed {
        return Some(name.to_string());
    }
    let ext = ext_name(old_name);
    if !ext.is_empty() && !ext_name(name).eq_ignore_ascii_case(ext) {
        return Some(format!("{name}{ext}"));
    }
    Some(name.to_string())
}

fn last_segment(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

/// `name_has_ext` = 트리가 확장자까지 보여 주고 받은 이름 — 그때만 확장자를 바꿀 수 있다
pub fn rename_entry(
    vault: &Path,
    rel: &str,
    typed: &str,
    name_has_ext: bool,
) -> Result<String, TreeEditError> {
    let full = movable_entry(vault, rel)?;
    let old_name = last_segment(rel);
    let name = clean_name(typed, old_name, name_has_ext || full.is_dir())
        .ok_or(TreeEditError::NameRule)?;
    let folder = rel.rfind('/').map_or("", |at| &rel[..at]);
    let next = rel_of(folder, &name);
    if next == rel {
        return Ok(next);
    }
    let parent = full.parent().ok_or(TreeEditError::EntryInvalid)?;
    // 대소문자만 바꾸는 이름은 macOS·Windows 에서 같은 파일이라 exists 가 참이다 — 그때는 막지 않는다
    let same_file = next.to_lowercase() == rel.to_lowercase();
    if !same_file && parent.join(&name).exists() {
        return Err(TreeEditError::NameTaken { name });
    }
    fs::rename(&full, parent.join(&name)).map_err(|e| io(&e))?;
    Ok(next)
}

pub fn move_entry(vault: &Path, rel: &str, to_folder: &str) -> Result<String, TreeEditError> {
    let full = movable_entry(vault, rel)?;
    if to_folder == "raw" || to_folder.starts_with("raw/") {
        return Err(TreeEditError::NoMoveIntoRaw);
    }
    let dir = folder_in(vault, to_folder).ok_or(TreeEditError::NoMoveThere)?;
    if to_folder == rel || to_folder.starts_with(&format!("{rel}/")) {
        return Err(TreeEditError::NoMoveIntoSelf);
    }
    let name = last_segment(rel).to_string();
    let next = rel_of(to_folder, &name);
    if next == rel {
        return Ok(next);
    }
    if dir.join(&name).exists() {
        return Err(TreeEditError::MoveTaken { name });
    }
    fs::rename(&full, dir.join(&name)).map_err(|e| match e.kind() {
        ErrorKind::NotFound => TreeEditError::EntryMissing,
        _ => io(&e),
    })?;
    Ok(next)
}
