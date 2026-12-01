//! 바깥 열기·창 닫기 명령(Electron 판 wiki-handlers openExternal·revealInFinder·openInBrowser, vault-handlers openInObsidian,
//! handlers closeWindow). 주소는 http·https·mailto 만, 경로는 보관함 안만 OS 에 넘긴다. 거절은 조용히(기록만 남긴다).
//! 문장은 화면이 사전으로 만든다. ui-hangul-ignore: 주석

use std::path::PathBuf;

use doki_vault::{FileKind, openable_in_vault, resolve_in_vault};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Serialize;
use specta::Type;
use tauri::State;

use crate::opener::{OpenRequest, openable_url};
use crate::state::AppState;

/// 자바스크립트 `encodeURIComponent` 가 남기는 글자
const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

fn send(state: &AppState, req: OpenRequest, what: &str) {
    if let Err(err) = state.open_elsewhere(req) {
        crate::doki_warn!("{what} failed: {err}");
    }
}

/// 외부 링크 — http·https·mailto 가 아니면 조용히 버린다
#[tauri::command(async)]
#[specta::specta]
pub fn open_external(state: State<'_, AppState>, url: String) {
    let Some(url) = openable_url(&url) else {
        crate::doki_warn!("refused to open an address with another scheme");
        return;
    };
    send(&state, OpenRequest::Url(url), "open external");
}

/// html·워드·파워포인트를 기본 앱으로 — 보관함 안, 실제 대상의 종류까지 맞아야 한다
#[tauri::command(async)]
#[specta::specta]
pub fn open_in_browser(state: State<'_, AppState>, rel: String) {
    let Some(vault) = state.vault_dir() else {
        return;
    };
    match openable_in_vault(&vault, &rel, &[FileKind::Html, FileKind::Office]) {
        Some(full) => send(&state, OpenRequest::Path(full), "open in browser"),
        None => crate::doki_warn!("refused to open a path that is not an html or office file here"),
    }
}

/// Finder 에서 보기 — 보관함 안 경로만
#[tauri::command(async)]
#[specta::specta]
pub fn reveal_in_finder(state: State<'_, AppState>, rel: String) {
    let Some(vault) = state.vault_dir() else {
        return;
    };
    match resolve_in_vault(&vault, &rel) {
        Some(full) => send(&state, OpenRequest::Reveal(full), "reveal in finder"),
        None => crate::doki_warn!("refused to reveal a path outside the vault"),
    }
}

/// Obsidian 으로 연 방법 — 앱이 안 열리면 폴더로
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum ObsidianVia {
    Obsidian,
    Folder,
}

/// Obsidian 열기 결과 — 성공
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
pub struct ObsidianOpened {
    pub via: ObsidianVia,
}

/// Obsidian 열기가 안 된 이유 — 문장은 어댑터가 사전으로
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum ObsidianFailure {
    NoVault,
    OutsideVault,
}

/// 보관함(또는 그 안 한 쪽)을 Obsidian 으로 — 열리지 않으면 같은 경로를 기본 앱(폴더)으로
#[tauri::command(async)]
#[specta::specta]
pub fn open_in_obsidian(
    state: State<'_, AppState>,
    rel: Option<String>,
) -> Result<ObsidianOpened, ObsidianFailure> {
    let vault = state.vault_dir().ok_or(ObsidianFailure::NoVault)?;
    let target: PathBuf = match rel.as_deref() {
        Some(rel) if !rel.is_empty() => {
            resolve_in_vault(&vault, rel).ok_or(ObsidianFailure::OutsideVault)?
        }
        _ => vault,
    };
    let url = format!(
        "obsidian://open?path={}",
        utf8_percent_encode(&target.to_string_lossy(), COMPONENT)
    );
    if state.open_elsewhere(OpenRequest::Url(url)).is_ok() {
        return Ok(ObsidianOpened {
            via: ObsidianVia::Obsidian,
        });
    }
    // 열지 못하면 앱이 없는 것 — 옛 판처럼 폴더 열기가 실패해도 알리지 않는다
    send(&state, OpenRequest::Path(target), "open vault folder");
    Ok(ObsidianOpened {
        via: ObsidianVia::Folder,
    })
}

/// 창 닫기 — 저장 안 한 글 버리기를 확인한 뒤 부른다
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseAction {
    /// 앱이 끝나는 중 — 앱을 끝낸다
    Quit,
    /// 그 창을 닫는다(macOS 는 닫기 요청이 숨기기로 바뀐다)
    Close,
}

pub fn close_action(quitting: bool) -> CloseAction {
    if quitting {
        CloseAction::Quit
    } else {
        CloseAction::Close
    }
}

/// 창을 닫는다. 옛 판의 "저장 안 한 글에 막혔던 업데이트 설치를 버리기 뒤에 잇기"는 없다 — Tauri 에는 종료가 막혔다는
/// 신호(will-prevent-unload)가 없고, 설치는 렌더러가 저장 안 한 글을 먼저 정리한 뒤에만 부른다.
/// 실제 창 다루기는 앱이 쥔 손잡이(`with_window_closer`)가 한다 — 명령은 런타임에 묶이지 않는다
#[tauri::command(async)]
#[specta::specta]
pub fn close_window(state: State<'_, AppState>) {
    state.close_app_window(close_action(state.is_quitting()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quitting_app_ends_otherwise_the_window_closes() {
        assert_eq!(close_action(true), CloseAction::Quit);
        assert_eq!(close_action(false), CloseAction::Close);
    }

    #[test]
    fn the_component_set_matches_encode_uri_component() {
        let enc = |s: &str| utf8_percent_encode(s, COMPONENT).to_string();
        assert_eq!(enc("/a b/한.md"), "%2Fa%20b%2F%ED%95%9C.md");
        assert_eq!(enc("-_.!~*'()"), "-_.!~*'()");
    }
}
