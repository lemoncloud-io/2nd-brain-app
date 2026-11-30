//! 보관함 열기·파일 트리·문서 읽기/저장 명령 — Electron 판 `vault-handlers.ts`(상태·열기·최근)와 `wiki-handlers.ts`(트리·읽기·저장·잠금).
//! 로직은 doki-vault, 여기는 상태·설정 연결과 오류 코드만. 무거운 일은 `async` 명령으로 main 스레드 밖에서. ui-hangul-ignore: 주석

use std::path::{Path, PathBuf};

use doki_vault::{DocKind, DocText, EditLock, TreeEntry, VaultKind, WriteError, WriteRefusal};
use serde::Serialize;
use specta::Type;
use tauri::State;

use crate::error::{CommandError, ErrorCode};
use crate::events;
use crate::state::AppState;

/// 열기 실패 사유 — 문구는 화면이 사전으로 만든다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case", tag = "code")]
pub enum VaultOpenError {
    /// 폴더가 아니거나 없다 — 빠진 항목과 고른 폴더
    NotVault { dir: String, missing: Vec<String> },
    /// 최근 목록에 없는 폴더
    NotRecent,
    /// 폴더 값이 비었거나 이상하다
    NoVaultDir,
}

/// `AppApi.getVaultStatus` 모양 — 열기 실패는 `error` 에 사유 종류로
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct VaultStatus {
    pub vault_dir: Option<String>,
    pub valid: bool,
    pub missing: Vec<String>,
    pub kind: Option<VaultKind>,
    pub recent_vaults: Vec<String>,
    pub error: Option<VaultOpenError>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct SavedDoc {
    /// 저장한 글의 sha256 — 편집기의 다음 저장 기준
    pub hash: String,
}

fn status(state: &AppState) -> VaultStatus {
    let settings = {
        let _guard = state.settings_lock();
        state.settings().load()
    };
    let recent_vaults = settings.recent_vault_dirs();
    let Some(dir) = state.vault_dir().or_else(|| settings.vault_dir()) else {
        return VaultStatus {
            vault_dir: None,
            valid: false,
            missing: Vec::new(),
            kind: None,
            recent_vaults,
            error: None,
        };
    };
    let vault_dir = Some(dir.to_string_lossy().into_owned());
    match doki_vault::open_vault(&dir) {
        Ok(kind) => VaultStatus {
            vault_dir,
            valid: true,
            missing: Vec::new(),
            kind: Some(kind),
            recent_vaults,
            error: None,
        },
        Err(missing) => VaultStatus {
            vault_dir,
            valid: false,
            missing,
            kind: None,
            recent_vaults,
            error: None,
        },
    }
}

fn with_error(state: &AppState, error: VaultOpenError) -> VaultStatus {
    VaultStatus {
        error: Some(error),
        ..status(state)
    }
}

/// 이 폴더를 열린 보관함으로 — 설정(마지막·최근)에 남기고 감시를 옮긴 뒤 탭들이 다시 읽게 알린다
fn switch_to(state: &AppState, dir: &Path) -> Result<VaultStatus, CommandError> {
    let dir = doki_settings::normalize_dir(dir);
    {
        let _guard = state.settings_lock();
        state
            .settings()
            .update(|s| s.open_vault_dir(&dir))
            .map_err(|err| CommandError::new(ErrorCode::SettingsWrite, err))?;
    }
    state.attach_vault(&dir);
    state.emit(events::WIKI_CHANGED, Vec::<String>::new());
    Ok(status(state))
}

/// 앱을 켤 때 — 마지막 보관함이 아직 폴더면 감시를 건다(설정은 그대로)
pub fn resume(state: &AppState) {
    let dir = {
        let _guard = state.settings_lock();
        state.settings().load().vault_dir()
    };
    if let Some(dir) = dir.filter(|d| d.is_dir()) {
        state.attach_vault(&dir);
    }
}

fn open_dir(state: &AppState) -> Result<PathBuf, CommandError> {
    state
        .vault_dir()
        .ok_or_else(|| CommandError::bare(ErrorCode::NoVault))
}

#[tauri::command(async)]
#[specta::specta]
pub fn vault_get_status(state: State<'_, AppState>) -> VaultStatus {
    status(&state)
}

/// 폴더를 골라 연다 — 뼈대 보관함이든 아무 폴더든 존재하는 폴더면 연다(아무 폴더는 읽기 중심).
/// 노트가 있는 보관함 아닌 폴더를 보관함으로 삼는 길(adopt)은 s08
#[tauri::command(async)]
#[specta::specta]
pub fn vault_open(state: State<'_, AppState>) -> Result<VaultStatus, CommandError> {
    let Some(dir) = state.pick_folder() else {
        return Ok(status(&state));
    };
    match doki_vault::open_vault(&dir) {
        Ok(_) => switch_to(&state, &dir),
        Err(missing) => Ok(with_error(
            &state,
            VaultOpenError::NotVault {
                dir: dir.to_string_lossy().into_owned(),
                missing,
            },
        )),
    }
}

/// 최근 보관함으로 — 경로는 목록 안의 것만 받는다
#[tauri::command(async)]
#[specta::specta]
pub fn vault_open_recent(
    state: State<'_, AppState>,
    dir: String,
) -> Result<VaultStatus, CommandError> {
    if dir.is_empty() || dir.len() > 4096 {
        return Ok(with_error(&state, VaultOpenError::NoVaultDir));
    }
    let wanted = doki_settings::normalize_vault_key(Path::new(&dir));
    let recents = {
        let _guard = state.settings_lock();
        state.settings().load().recent_vault_dirs()
    };
    // 목록에 적힌 그 폴더를 연다 — 입력은 고를 때만 쓴다
    let Some(entry) = recents
        .iter()
        .find(|entry| doki_settings::normalize_vault_key(Path::new(entry)) == wanted)
    else {
        return Ok(with_error(&state, VaultOpenError::NotRecent));
    };
    let dir = PathBuf::from(entry);
    match doki_vault::open_vault(&dir) {
        Ok(_) => switch_to(&state, &dir),
        Err(missing) => Ok(with_error(
            &state,
            VaultOpenError::NotVault {
                dir: dir.to_string_lossy().into_owned(),
                missing,
            },
        )),
    }
}

#[tauri::command(async)]
#[specta::specta]
pub fn vault_list_tree(state: State<'_, AppState>) -> Result<Vec<TreeEntry>, CommandError> {
    let dir = open_dir(&state)?;
    doki_vault::vault_tree(&dir).map_err(|err| {
        // 원문(경로·시스템 코드)은 detail 로만 — 화면에는 할 일을 말한다
        CommandError::new(ErrorCode::TreeFailed, err)
    })
}

#[tauri::command(async)]
#[specta::specta]
pub fn wiki_read_page(state: State<'_, AppState>, rel: String) -> Result<DocText, CommandError> {
    if rel.is_empty() {
        return Err(CommandError::bare(ErrorCode::BadPath));
    }
    let dir = open_dir(&state)?;
    doki_vault::read_doc(&dir, &rel).ok_or_else(|| CommandError::bare(ErrorCode::PageUnreadable))
}

fn refusal(refusal: WriteRefusal) -> CommandError {
    let (code, detail) = match refusal {
        WriteRefusal::BadPath => (ErrorCode::BadPath, ""),
        WriteRefusal::MdOnly => (ErrorCode::MdOnly, ""),
        WriteRefusal::TextOnly => (ErrorCode::TextOnly, ""),
        WriteRefusal::Locked(lock) => (ErrorCode::EditLocked, lock_name(lock)),
        WriteRefusal::IngestBusy => (ErrorCode::IngestBusy, ""),
        WriteRefusal::NoDefaultBranch => (ErrorCode::NoDefaultBranch, ""),
        WriteRefusal::DraftPending => (ErrorCode::DraftPending, ""),
        WriteRefusal::TeamPending => (ErrorCode::TeamPending, ""),
        WriteRefusal::ConflictPending => (ErrorCode::ConflictPending, ""),
        WriteRefusal::MidMerge => (ErrorCode::MidMerge, ""),
        WriteRefusal::FileGone => (ErrorCode::FileGone, ""),
        WriteRefusal::FileChanged => (ErrorCode::FileChanged, ""),
    };
    CommandError::new(code, detail)
}

const fn lock_name(lock: EditLock) -> &'static str {
    match lock {
        EditLock::Ingest => "ingest",
        EditLock::Finalize => "finalize",
        EditLock::Note => "note",
    }
}

/// 위키화·확정·노트 쓰기 진행 — 그 활동을 옮기는 슬라이스(s13·s14·s17)가 채운다
fn edit_lock(_state: &AppState, _dir: &Path) -> Option<EditLock> {
    None
}

fn write(
    state: &AppState,
    rel: &str,
    text: &str,
    base_hash: &str,
    kind: DocKind,
) -> Result<SavedDoc, CommandError> {
    let dir = open_dir(state)?;
    let git = state
        .git()
        .ok_or_else(|| CommandError::bare(ErrorCode::GitMissing))?;
    // 받기가 fetch 를 기다리는 사이에 커밋이 끼지 않게 같은 줄에 선다
    let _guard = state.vault_git_lock();
    let lock = edit_lock(state, &dir);
    match doki_vault::write_doc(git, &dir, rel, text, base_hash, kind, lock) {
        Ok(ok) => Ok(SavedDoc { hash: ok.hash }),
        Err(WriteError::Refused(r)) => Err(refusal(r)),
        Err(WriteError::Failed(detail)) => {
            eprintln!("[doki] could not save {rel}: {detail}");
            Err(CommandError::new(ErrorCode::SaveFailed, detail))
        }
    }
}

/// 편집 저장 — `edit: <slug>` 커밋. 잠금·충돌은 오류 코드로 거절
#[tauri::command(async)]
#[specta::specta]
pub fn wiki_write_page(
    state: State<'_, AppState>,
    rel: String,
    text: String,
    base_hash: String,
) -> Result<SavedDoc, CommandError> {
    write(&state, &rel, &text, &base_hash, DocKind::Markdown)
}

/// 글·코드 파일 편집 저장 — md 는 `wiki_write_page` 로만
#[tauri::command(async)]
#[specta::specta]
pub fn vault_write_text(
    state: State<'_, AppState>,
    rel: String,
    text: String,
    base_hash: String,
) -> Result<SavedDoc, CommandError> {
    write(&state, &rel, &text, &base_hash, DocKind::Text)
}

/// 편집 잠금 — None 이면 저장할 수 있다
#[tauri::command(async)]
#[specta::specta]
pub fn wiki_get_edit_lock(state: State<'_, AppState>) -> Result<Option<EditLock>, CommandError> {
    let dir = open_dir(&state)?;
    Ok(edit_lock(&state, &dir))
}
