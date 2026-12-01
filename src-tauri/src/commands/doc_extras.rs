//! 문서 곁기능 명령 — 북마크·첨부·템플릿 목록·체크박스 수·`.base` 입력(Electron 판 `wiki-handlers.ts` 의 listBookmarks·
//! toggleBookmark·saveAttachment·listTemplates·checkboxCounts·readBase). 규칙은 doki-vault `doc_extras`·doki-wiki,
//! 여기는 열린 보관함과 입력 검사만. 문장은 화면이 사전으로 만든다. ui-hangul-ignore: 주석

use std::collections::HashMap;
use std::path::PathBuf;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use doki_vault::{ATTACHMENT_MAX_BYTES, DocExtraError, TemplateEntry};
use doki_wiki::{BaseSource, CheckboxCount, Collator};
use serde::Serialize;
use specta::Type;
use tauri::State;

use crate::state::AppState;

/// 곁기능이 안 된 이유 — 종류로 주고 문장은 어댑터가 사전으로 만든다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum DocExtraFailure {
    /// 열린 보관함이 없다
    NoVault,
    /// 빈 경로
    BadPath,
    /// 첨부 바이트를 base64 로 풀 수 없다
    BadRequest,
    /// 규칙에 걸렸다
    Refused { why: DocExtraError },
    /// 파일 시스템 오류 — 원문은 "자세히" 에 접는다
    Failed { detail: String },
}

fn open_dir(state: &AppState) -> Result<PathBuf, DocExtraFailure> {
    state.vault_dir().ok_or(DocExtraFailure::NoVault)
}

fn refused(err: DocExtraError) -> DocExtraFailure {
    match err {
        DocExtraError::Io { detail } => DocExtraFailure::Failed { detail },
        why => DocExtraFailure::Refused { why },
    }
}

/// 북마크한 문서 경로 — 열린 보관함이 없으면 빈 목록
#[tauri::command(async)]
#[specta::specta]
pub fn vault_list_bookmarks(state: State<'_, AppState>) -> Vec<String> {
    state
        .vault_dir()
        .map_or_else(Vec::new, |dir| doki_vault::list_bookmarks(&dir))
}

/// 북마크를 달거나 뗀다 — 바뀐 목록을 돌려준다
#[tauri::command(async)]
#[specta::specta]
pub fn vault_toggle_bookmark(
    state: State<'_, AppState>,
    rel: String,
) -> Result<Vec<String>, DocExtraFailure> {
    if rel.is_empty() {
        return Err(DocExtraFailure::BadPath);
    }
    let dir = open_dir(&state)?;
    doki_vault::toggle_bookmark(&dir, &rel, jiff::Timestamp::now().as_millisecond())
        .map_err(refused)
}

/// 붙여넣거나 끌어 놓은 파일을 `attachments/` 에 둔다 — 바이트는 base64 로 온다(JSON 숫자 배열은 20MB 에서 느리다).
/// 돌려주는 것은 보관함 상대경로
#[tauri::command(async)]
#[specta::specta]
pub fn wiki_save_attachment(
    state: State<'_, AppState>,
    name: String,
    data: String,
) -> Result<String, DocExtraFailure> {
    let dir = open_dir(&state)?;
    // 풀기 전에 길이로 거른다 — 상한을 넘는 문자열을 통째로 풀어 메모리에 올리지 않는다
    if data.len() > ATTACHMENT_MAX_BYTES.div_ceil(3) * 4 {
        return Err(refused(DocExtraError::AttachTooBig));
    }
    let bytes = STANDARD
        .decode(data.as_bytes())
        .map_err(|_| DocExtraFailure::BadRequest)?;
    let stamp = jiff::Zoned::now().strftime("%Y%m%d%H%M%S").to_string();
    doki_vault::save_attachment(&dir, &name, &bytes, &stamp).map_err(|err| {
        if let DocExtraError::Io { detail } = &err {
            crate::doki_warn!("could not add the attachment: {detail}");
        }
        refused(err)
    })
}

/// `templates/` 바로 아래 마크다운 — 열린 보관함이 없으면 빈 목록
#[tauri::command(async)]
#[specta::specta]
pub fn wiki_list_templates(state: State<'_, AppState>) -> Vec<TemplateEntry> {
    let Some(dir) = state.vault_dir() else {
        return Vec::new();
    };
    let collator = Collator::new();
    doki_vault::list_templates(&dir, |a, b| collator.cmp(a, b))
}

/// 트리 진행 고리 — 펼친 폴더의 md 를 한 번에 센다. 체크박스가 없는 문서는 빠진다. 보관함이 없으면 빈 답
#[tauri::command(async)]
#[specta::specta]
pub fn wiki_checkbox_counts(
    state: State<'_, AppState>,
    rels: Vec<String>,
) -> HashMap<String, CheckboxCount> {
    state
        .vault_dir()
        .map_or_else(HashMap::new, |dir| doki_wiki::checkbox_counts(&dir, &rels))
}

/// `.base` 원문과 표에 넣을 보관함 노트들 — 식·필터·뷰 계산은 화면(`shared/bases`)이 한다
#[tauri::command(async)]
#[specta::specta]
pub fn vault_read_base(
    state: State<'_, AppState>,
    rel: String,
) -> Result<BaseSource, DocExtraFailure> {
    let dir = open_dir(&state)?;
    doki_wiki::base_source(state.pages(), &dir, &rel).map_err(refused)
}
