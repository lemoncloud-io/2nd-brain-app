//! 파일 트리 편집 명령 — 새 노트·새 폴더·이름 바꾸기·옮기기·휴지통(Electron 판 `wiki-handlers.ts` 의 treeAction·entryAction·trash).
//! 규칙은 doki-vault `tree_edit`, 여기는 열린 보관함·바쁨 판정·커밋·완료 알림만. 이름 바꾸기·옮기기·휴지통은 `edit:` 커밋 하나를
//! 남긴다(새 노트·새 폴더는 비어 있어 첫 저장이 담는다). 문장은 화면이 사전으로 만든다. ui-hangul-ignore: 주석

use std::path::PathBuf;

use doki_vault::{INGEST_LOCK, TreeEditError};
use serde::Serialize;
use specta::Type;
use tauri::State;

use crate::events;
use crate::state::AppState;

/// 트리 편집이 안 된 이유 — 종류로 주고 문장은 어댑터가 사전으로 만든다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum TreeEditFailure {
    /// 열린 보관함이 없다
    NoVault,
    /// 위키화·확정·노트 쓰기 등 AI 가 보관함을 쓰는 중
    AiWriting,
    /// 위키 초안 만들기(잠금 파일)가 보관함을 쓰는 중
    IngestWriting,
    /// 이름·자리 규칙에 걸렸다
    Refused { why: TreeEditError },
    /// 파일 시스템·휴지통 오류 — 원문은 "자세히" 에 접는다
    Failed { detail: String },
}

fn open_dir(state: &AppState) -> Result<PathBuf, TreeEditFailure> {
    state.vault_dir().ok_or(TreeEditFailure::NoVault)
}

/// 이름 바꾸기·옮기기·지우기 — 위키화·확정·채팅 쓰기 중에는 그 도구가 보관함을 쥐고 있다
fn busy(state: &AppState, dir: &std::path::Path) -> Result<(), TreeEditFailure> {
    if state.activity_holder(dir).is_some() {
        return Err(TreeEditFailure::AiWriting);
    }
    if dir.join(INGEST_LOCK).exists() {
        return Err(TreeEditFailure::IngestWriting);
    }
    Ok(())
}

fn refused(err: TreeEditError) -> TreeEditFailure {
    match err {
        TreeEditError::Io { detail } => TreeEditFailure::Failed { detail },
        why => TreeEditFailure::Refused { why },
    }
}

/// 이름 바꾸기·옮기기·휴지통을 커밋 하나로 남긴다 — 파일은 이미 옮겼으니 커밋을 못 해도 실패로 돌리지 않고 기록만 남긴다
fn commit_change(state: &AppState, dir: &std::path::Path, paths: &[&str], message: &str) {
    let Some(git) = state.git() else {
        return;
    };
    if let Err(err) = doki_vault::commit_tree_change(git, dir, paths, message) {
        crate::doki_warn!("could not commit the tree change ({message}): {err}");
    }
}

/// 이름 바꾸기·옮기기 — 자리가 바뀌었으면 옛 자리와 새 자리를 한 커밋으로 남기고 트리에 알린다
fn relocated(state: &AppState, dir: &std::path::Path, verb: &str, rel: &str, next: &str) {
    if next != rel {
        commit_change(
            state,
            dir,
            &[rel, next],
            &format!("edit: {verb} {rel} -> {next}"),
        );
    }
    changed(state, &[rel, next]);
}

/// 폴더는 감시가 알리지 않는다(확장자 없는 경로) — 트리가 다시 읽게 알린다
fn changed(state: &AppState, rels: &[&str]) {
    state.emit(
        events::WIKI_CHANGED,
        rels.iter().map(ToString::to_string).collect::<Vec<_>>(),
    );
}

/// 새 노트 — `name` 이 없으면 기본 이름(`untitled`, 사전 값)에 번호를 붙인다. 돌려주는 것은 보관함 상대경로
#[tauri::command(async)]
#[specta::specta]
pub fn vault_create_note(
    state: State<'_, AppState>,
    folder: String,
    name: Option<String>,
    untitled: String,
) -> Result<String, TreeEditFailure> {
    let dir = open_dir(&state)?;
    let rel =
        doki_vault::create_note(&dir, &folder, name.as_deref(), &untitled).map_err(refused)?;
    changed(&state, &[&rel]);
    Ok(rel)
}

#[tauri::command(async)]
#[specta::specta]
pub fn vault_create_folder(
    state: State<'_, AppState>,
    parent: String,
    name: Option<String>,
    new_folder: String,
) -> Result<String, TreeEditFailure> {
    let dir = open_dir(&state)?;
    let rel =
        doki_vault::create_folder(&dir, &parent, name.as_deref(), &new_folder).map_err(refused)?;
    changed(&state, &[&rel]);
    Ok(rel)
}

/// `name_has_ext` = 트리가 확장자까지 보여 주고 받은 이름
#[tauri::command(async)]
#[specta::specta]
pub fn vault_rename_entry(
    state: State<'_, AppState>,
    rel: String,
    name: String,
    name_has_ext: bool,
) -> Result<String, TreeEditFailure> {
    let dir = open_dir(&state)?;
    busy(&state, &dir)?;
    let _guard = state.vault_git_lock();
    let next = doki_vault::rename_entry(&dir, &rel, &name, name_has_ext).map_err(refused)?;
    relocated(&state, &dir, "rename", &rel, &next);
    Ok(next)
}

#[tauri::command(async)]
#[specta::specta]
pub fn vault_move_entry(
    state: State<'_, AppState>,
    rel: String,
    to_folder: String,
) -> Result<String, TreeEditFailure> {
    let dir = open_dir(&state)?;
    busy(&state, &dir)?;
    let _guard = state.vault_git_lock();
    let next = doki_vault::move_entry(&dir, &rel, &to_folder).map_err(refused)?;
    relocated(&state, &dir, "move", &rel, &next);
    Ok(next)
}

/// OS 휴지통으로 — 영구 삭제하지 않는다
#[tauri::command(async)]
#[specta::specta]
pub fn vault_trash_entry(state: State<'_, AppState>, rel: String) -> Result<(), TreeEditFailure> {
    let dir = open_dir(&state)?;
    busy(&state, &dir)?;
    let _guard = state.vault_git_lock();
    let full = doki_vault::movable_entry(&dir, &rel).map_err(refused)?;
    state.trash(&full).map_err(|detail| {
        crate::doki_warn!("could not move to trash {rel}: {detail}");
        TreeEditFailure::Failed { detail }
    })?;
    // 휴지통에서 되살리면 다음 저장이 다시 담는다
    commit_change(&state, &dir, &[&rel], &format!("edit: delete {rel}"));
    changed(&state, &[&rel]);
    Ok(())
}
