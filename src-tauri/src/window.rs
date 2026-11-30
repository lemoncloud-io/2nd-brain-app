//! 앱 창 다루기 — macOS 메뉴(닫기 항목 없음, ⌘W 는 탭 닫기)·닫으면 숨기기·Dock 에서 다시 꺼내기
//! (Electron 판 index.ts close·activate, menu/app-menu.ts). ui-hangul-ignore: 주석

use std::time::Duration;

use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

/// 전체 화면에서 나오는 동안 기다린다 — 전체 화면 Space 째 숨기지 않게
const LEAVE_FULLSCREEN: Duration = Duration::from_millis(700);

/// 창을 숨긴다 — 전체 화면이면 먼저 나온 뒤
pub fn hide<R: Runtime>(window: &WebviewWindow<R>) {
    if window.is_fullscreen().unwrap_or(false) {
        if let Err(err) = window.set_fullscreen(false) {
            crate::doki_warn!("leave full screen before hiding: {err}");
        }
        let later = window.clone();
        std::thread::spawn(move || {
            std::thread::sleep(LEAVE_FULLSCREEN);
            if let Err(err) = later.hide() {
                crate::doki_warn!("hide window: {err}");
            }
        });
    } else if let Err(err) = window.hide() {
        crate::doki_warn!("hide window: {err}");
    }
}

/// 닫아 숨긴 창을 그대로 꺼낸다 — 탭·채팅·쓰던 글이 닫기 전 그대로다
pub fn show<R: Runtime>(app: &AppHandle<R>) {
    let Some(window) = app.get_webview_window(crate::nav::APP_WEBVIEW) else {
        return;
    };
    for step in [window.unminimize(), window.show(), window.set_focus()] {
        if let Err(err) = step {
            crate::doki_warn!("show window: {err}");
        }
    }
}

/// macOS 앱 메뉴 — 기본 메뉴의 창 닫기(⌘W)가 탭 닫기를 가로채기 전에 뺀다.
/// Edit(잘라내기·복사·붙여넣기)와 종료(⌘Q)는 그대로 둔다 — 입력칸 단축키가 메뉴에 기대 산다
#[cfg(target_os = "macos")]
pub fn app_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<tauri::menu::Menu<R>> {
    use tauri::menu::{MenuBuilder, SubmenuBuilder};
    let name = app.package_info().name.clone();
    let main = SubmenuBuilder::new(app, name)
        .about(None)
        .separator()
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .quit()
        .build()?;
    let edit = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;
    let window = SubmenuBuilder::new(app, "Window")
        .minimize()
        .maximize()
        .build()?;
    MenuBuilder::new(app)
        .items(&[&main, &edit, &window])
        .build()
}
