//! 저장 안 한 편집이 있을 때 창 닫기·종료를 막는 가드 — 렌더러가 편집 표시를 밀고(`app_set_editor_dirty`),
//! 닫기 요청·종료 요청이 오면 막고 `app:close-blocked` 를 내며, 버리기를 고른 `close_window` 가 그 닫기·종료를 잇는다.
//! 실제 창 대신 주입한 훅이 기록한다. ui-hangul-ignore: 테스트 주석

use std::sync::{Arc, Mutex};

use doki_lib::commands::open::CloseAction;
use doki_lib::state::CloseVerdict;
use doki_lib::{AppInfo, AppState, Platform, specta_builder};
use doki_settings::SettingsStore;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Manager, WebviewWindow, WebviewWindowBuilder};

type Emitted = Arc<Mutex<Vec<(String, Value)>>>;

struct Harness {
    app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    emitted: Emitted,
    closed: Arc<Mutex<Vec<CloseAction>>>,
    _dir: tempfile::TempDir,
}

fn harness(platform: Platform) -> Harness {
    let dir = tempfile::tempdir().unwrap();
    let emitted: Emitted = Arc::default();
    let seen = emitted.clone();
    let closed: Arc<Mutex<Vec<CloseAction>>> = Arc::default();
    let closes = closed.clone();
    let mut info = AppInfo::current("0");
    info.platform = platform;
    let state = AppState::new(
        SettingsStore::new(dir.path()),
        info,
        move |event, payload| {
            seen.lock().unwrap().push((event.to_string(), payload));
        },
    )
    .with_window_closer(move |action| closes.lock().unwrap().push(action));
    let app = mock_builder()
        .manage(state)
        .invoke_handler(specta_builder::<MockRuntime>().invoke_handler())
        .build(mock_context(noop_assets()))
        .expect("mock app");
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .expect("main window");
    Harness {
        app,
        window,
        emitted,
        closed,
        _dir: dir,
    }
}

impl Harness {
    fn call(&self, cmd: &str, args: Value) -> Result<Value, Value> {
        get_ipc_response(
            &self.window,
            InvokeRequest {
                cmd: cmd.into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: doki_lib::nav::APP_ORIGIN.parse().unwrap(),
                body: InvokeBody::Json(args),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
        .map(|body| body.deserialize::<Value>().unwrap())
    }

    fn state(&self) -> tauri::State<'_, AppState> {
        self.app.state::<AppState>()
    }

    fn blocked(&self) -> Vec<Value> {
        self.emitted
            .lock()
            .unwrap()
            .iter()
            .filter(|(event, _)| event == "app:close-blocked")
            .map(|(_, payload)| payload.clone())
            .collect()
    }
}

#[test]
fn a_dirty_editor_stops_the_window_from_closing_and_says_so() {
    let h = harness(Platform::Win32);
    h.call("app_set_editor_dirty", json!({ "dirty": true }))
        .unwrap();
    assert_eq!(h.state().close_verdict(), CloseVerdict::Block);
    assert_eq!(h.blocked(), vec![json!({ "action": "close" })]);
}

#[test]
fn a_clean_editor_lets_the_window_close_or_hide() {
    let win = harness(Platform::Win32);
    assert_eq!(win.state().close_verdict(), CloseVerdict::Allow);
    win.call("app_set_editor_dirty", json!({ "dirty": true }))
        .unwrap();
    win.call("app_set_editor_dirty", json!({ "dirty": false }))
        .unwrap();
    assert_eq!(win.state().close_verdict(), CloseVerdict::Allow);
    assert!(win.blocked().is_empty());

    // macOS 의 닫기는 숨기기 — 글을 잃지 않으니 dirty 여도 묻지 않는다
    let mac = harness(Platform::Darwin);
    assert_eq!(mac.state().close_verdict(), CloseVerdict::Hide);
    mac.call("app_set_editor_dirty", json!({ "dirty": true }))
        .unwrap();
    assert_eq!(mac.state().close_verdict(), CloseVerdict::Hide);
    assert!(mac.blocked().is_empty());
}

#[test]
fn a_quit_request_with_unsaved_edits_is_stopped_and_a_clean_one_goes_through() {
    let h = harness(Platform::Darwin);
    h.call("app_set_editor_dirty", json!({ "dirty": true }))
        .unwrap();
    assert!(h.state().quit_prevented(None), "⌘Q·Dock 종료는 막힌다");
    assert_eq!(h.blocked(), vec![json!({ "action": "quit" })]);
    assert!(!h.state().is_quitting(), "막힌 종료는 시작된 게 아니다");

    let clean = harness(Platform::Darwin);
    assert!(!clean.state().quit_prevented(None));
    assert!(clean.state().is_quitting());
    assert!(clean.blocked().is_empty());
}

#[test]
fn a_quit_the_program_asks_for_is_never_stopped() {
    let h = harness(Platform::Darwin);
    h.call("app_set_editor_dirty", json!({ "dirty": true }))
        .unwrap();
    // 업데이트 재시작처럼 코드를 가진 exit — 렌더러가 이미 버리기를 확인했거나 앱이 끝낼 때다
    assert!(!h.state().quit_prevented(Some(0)));
    assert!(h.blocked().is_empty());
}

#[test]
fn closing_after_the_discard_confirmation_closes_the_window() {
    let h = harness(Platform::Win32);
    h.call("app_set_editor_dirty", json!({ "dirty": true }))
        .unwrap();
    assert_eq!(h.state().close_verdict(), CloseVerdict::Block);
    h.call("close_window", json!({})).unwrap();
    assert_eq!(*h.closed.lock().unwrap(), vec![CloseAction::Close]);
    // 확인된 닫기는 편집 표시를 풀어 두었으니 다시 막지 않는다
    assert_eq!(h.state().close_verdict(), CloseVerdict::Allow);
}

#[test]
fn closing_after_a_blocked_quit_carries_the_quit_on() {
    let h = harness(Platform::Darwin);
    h.call("app_set_editor_dirty", json!({ "dirty": true }))
        .unwrap();
    assert!(h.state().quit_prevented(None));
    h.call("close_window", json!({})).unwrap();
    assert_eq!(*h.closed.lock().unwrap(), vec![CloseAction::Quit]);
    // 잇는 종료는 프로그램이 부른 exit(코드 있음)라 다시 막히지 않고, 대기 표시도 한 번만 쓴다
    assert!(!h.state().quit_prevented(Some(0)));
    h.call("close_window", json!({})).unwrap();
    assert_eq!(
        *h.closed.lock().unwrap(),
        vec![CloseAction::Quit, CloseAction::Close]
    );
}
