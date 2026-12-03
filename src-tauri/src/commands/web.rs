//! 웹 탭 명령 — 문서 자리에 띄우는 웹 페이지(Electron 판 `ipc/web-handlers.ts`).
//! 규칙은 `doki_web::tabs::Tabs`(탭 id·주소·자리·한 창에 보이는 view 하나), 실물은 `web::TauriWebPort`.
//! 잘못된 탭 id·주소·자리는 오류가 아니라 "아무 일도 없다"(옛 판과 같다). 문장은 어댑터가 사전으로 만든다.
//! 웹 view 를 만들고 페이지를 읽는 일은 main 스레드를 기다리므로 명령은 모두 async 다. ui-hangul-ignore: 주석

use base64::Engine;
use doki_clip::service::{ClipOutcome, ClipRefusal, ClipTime, MAX_PAGE_BYTES, add_page};
use doki_web::policy::{Rect, is_tab_id};
use doki_web::tabs::PageRead;
use serde::Deserialize;
use specta::Type;
use tauri::State;

use crate::commands::clip::clip_vault;
use crate::error::{CommandError, ErrorCode};
use crate::state::AppState;

/// 렌더러 CSS px 기준 사각형 — Rust 가 앱 화면 확대 배율을 곱한다(지금은 확대가 없어 1)
#[derive(Debug, Clone, Copy, Deserialize, Type)]
pub struct WebRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl From<WebRect> for Rect {
    fn from(rect: WebRect) -> Self {
        Rect {
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: rect.height,
        }
    }
}

/// 앱 화면 확대 배율 — Tauri 판은 메뉴 확대(⌘+)가 없어 늘 1 이다
const APP_ZOOM: f64 = 1.0;

fn failed(what: &str, err: impl std::fmt::Display) -> CommandError {
    crate::doki_warn!("web tab {what} task failed: {err}");
    CommandError::bare(ErrorCode::SaveFailed)
}

/// 다른 스레드에서 돈다 — view 를 만들거나 페이지를 읽을 때 main 스레드를 기다리므로 명령 스레드에서 직접 돌지 않는다
async fn blocking<T: Send + 'static>(
    what: &'static str,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, CommandError> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|err| failed(what, err))
}

/// 그 탭의 웹 view 가 없으면 만들어 주소를 연다 — 이미 있으면 그대로 둔다
#[tauri::command]
#[specta::specta]
pub async fn web_ensure(
    state: State<'_, AppState>,
    tab_id: String,
    url: String,
) -> Result<(), CommandError> {
    let handle = state.web_handle();
    blocking("ensure", move || handle.ensure(&tab_id, &url)).await
}

/// 그 탭의 웹 view 를 그 주소로 옮긴다(없으면 만든다). http(s) 가 아니면 거절해 false
#[tauri::command]
#[specta::specta]
pub async fn web_navigate(
    state: State<'_, AppState>,
    tab_id: String,
    url: String,
) -> Result<bool, CommandError> {
    let handle = state.web_handle();
    blocking("navigate", move || handle.navigate(&tab_id, &url)).await
}

/// 그 탭의 view 를 사각형에 띄운다(같은 창의 다른 웹 view 는 숨는다). null 이면 숨긴다
#[tauri::command]
#[specta::specta]
pub async fn web_set_bounds(
    state: State<'_, AppState>,
    tab_id: String,
    rect: Option<WebRect>,
) -> Result<(), CommandError> {
    let handle = state.web_handle();
    blocking("set bounds", move || {
        handle.set_bounds(&tab_id, rect.map(Rect::from), APP_ZOOM);
    })
    .await
}

/// 탭을 닫았다 — view 를 파기한다. 없는 탭이면 아무 일도 없다
#[tauri::command]
#[specta::specta]
pub async fn web_close(state: State<'_, AppState>, tab_id: String) -> Result<(), CommandError> {
    let handle = state.web_handle();
    blocking("close", move || handle.close(&tab_id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn web_back(state: State<'_, AppState>, tab_id: String) -> Result<(), CommandError> {
    let handle = state.web_handle();
    blocking("back", move || handle.back(&tab_id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn web_forward(state: State<'_, AppState>, tab_id: String) -> Result<(), CommandError> {
    let handle = state.web_handle();
    blocking("forward", move || handle.forward(&tab_id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn web_reload(state: State<'_, AppState>, tab_id: String) -> Result<(), CommandError> {
    let handle = state.web_handle();
    blocking("reload", move || handle.reload(&tab_id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn web_stop(state: State<'_, AppState>, tab_id: String) -> Result<(), CommandError> {
    let handle = state.web_handle();
    blocking("stop", move || handle.stop(&tab_id)).await
}

/// 지금 그려진 페이지를 자료(Clippings)로 담는다 — 서버에서 다시 받지 않아 로그인 뒤 페이지도 담긴다.
/// 같은 탭을 이미 담는 중이면 `page-saving`, 보관함이 없거나 바쁘면 그 이유로 거절한다
#[tauri::command]
#[specta::specta]
pub async fn web_clip(
    state: State<'_, AppState>,
    tab_id: String,
) -> Result<ClipOutcome, CommandError> {
    let refused = |reason| Ok(ClipOutcome::Refused { reason });
    if !is_tab_id(&tab_id) {
        return refused(ClipRefusal::PageUnreadable);
    }
    // 두 번 눌러 같은 페이지를 두 개 쓰지 않는다 — 자리는 끝나면(실패해도) 풀린다
    let web = state.web_handle();
    let Some(ticket) = web.begin_clip(&tab_id) else {
        return refused(ClipRefusal::PageSaving);
    };
    let vault = match clip_vault(&state) {
        Ok(dir) => dir,
        Err(reason) => return refused(reason),
    };
    blocking("clip", move || {
        let _ticket = ticket;
        match web.read_page(&tab_id, MAX_PAGE_BYTES) {
            PageRead::Html { url, html } => add_page(&vault, &url, &html, ClipTime::now()),
            PageRead::TooBig => ClipOutcome::Refused {
                reason: ClipRefusal::PageTooBig {
                    megabytes: (MAX_PAGE_BYTES / 1024 / 1024) as u32,
                },
            },
            PageRead::Unreadable | PageRead::Gone => ClipOutcome::Refused {
                reason: ClipRefusal::PageUnreadable,
            },
        }
    })
    .await
}

/// 지금 보이는 페이지 모습(PNG data URL) — 앱 창이 페이지를 덮는 동안 view 대신 깐다. 못 찍으면 null
#[tauri::command]
#[specta::specta]
pub async fn web_capture(
    state: State<'_, AppState>,
    tab_id: String,
) -> Result<Option<String>, CommandError> {
    let web = state.web_handle();
    blocking("capture", move || {
        web.capture(&tab_id).map(|png| {
            format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(png)
            )
        })
    })
    .await
}
