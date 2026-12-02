//! 설정 명령을 이름·인자로 불러 본다 — tauri mock runtime + 실제 invoke 처리(플랜 Boundaries: 명령이 안 이어진 상태를 막는다).
//! ui-hangul-ignore: 테스트 주석

use std::sync::{Arc, Mutex};

use doki_lib::{AppInfo, AppState, events, specta_builder};
use doki_settings::{Language, SettingsStore, Theme};
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, WebviewWindow, WebviewWindowBuilder};

type Seen = Arc<Mutex<Vec<(String, Value)>>>;

struct Harness {
    _app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    events: Seen,
}

fn harness(dir: &std::path::Path) -> Harness {
    let events: Seen = Arc::default();
    let seen = events.clone();
    let state = AppState::new(
        SettingsStore::new(dir),
        AppInfo::current("9.9.9"),
        move |event, payload| seen.lock().unwrap().push((event.to_string(), payload)),
    );
    let app = mock_builder()
        .manage(state)
        .invoke_handler(specta_builder::<MockRuntime>().invoke_handler())
        .build(mock_context(noop_assets()))
        .expect("mock app");
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .expect("main window");
    Harness {
        _app: app,
        window,
        events,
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
}

#[test]
fn app_info_has_the_renderer_shape() {
    let dir = tempfile::tempdir().unwrap();
    let h = harness(dir.path());
    let info = h.call("app_get_info", json!({})).unwrap();
    assert_eq!(info["version"], "9.9.9");
    assert!(
        ["darwin", "win32", "linux"].contains(&info["platform"].as_str().unwrap()),
        "{info}"
    );
    assert!(
        info["runtimeVersion"]
            .as_str()
            .unwrap()
            .starts_with("tauri ")
    );
}

#[test]
fn theme_language_and_prefs_are_saved_and_restored() {
    let dir = tempfile::tempdir().unwrap();
    {
        let h = harness(dir.path());
        assert_eq!(h.call("settings_get_language", json!({})).unwrap(), "ko");
        assert_eq!(
            h.call("settings_set_theme", json!({ "theme": "dark" }))
                .unwrap(),
            "dark"
        );
        assert_eq!(
            h.call("settings_set_language", json!({ "language": "en" }))
                .unwrap(),
            "en"
        );
        assert_eq!(
            h.call(
                "settings_set_ui_prefs",
                json!({ "prefs": { "showFileExtensions": true } })
            )
            .unwrap(),
            json!({ "showFileExtensions": true, "showChatMeters": false })
        );
        assert_eq!(
            h.call(
                "settings_set_onboarding_purpose",
                json!({ "text": "  공부\n기록 " })
            )
            .unwrap(),
            "공부 기록"
        );
    }

    // 앱을 다시 켠 것 — 새 상태가 같은 폴더를 읽는다
    let h = harness(dir.path());
    assert_eq!(h.call("settings_get_language", json!({})).unwrap(), "en");
    assert_eq!(
        h.call("settings_get_ui_prefs", json!({})).unwrap(),
        json!({ "showFileExtensions": true, "showChatMeters": false })
    );
    assert_eq!(
        h.call("settings_get_onboarding_purpose", json!({}))
            .unwrap(),
        "공부 기록"
    );
    let boot = AppState::new(
        SettingsStore::new(dir.path()),
        AppInfo::current("0"),
        |_, _| {},
    )
    .boot();
    assert_eq!((boot.theme, boot.language), (Theme::Dark, Language::En));
}

#[test]
fn an_empty_purpose_clears_the_saved_answer() {
    let dir = tempfile::tempdir().unwrap();
    let h = harness(dir.path());
    h.call("settings_set_onboarding_purpose", json!({ "text": "x" }))
        .unwrap();
    assert_eq!(
        h.call("settings_set_onboarding_purpose", json!({ "text": "   " }))
            .unwrap(),
        Value::Null
    );
    assert_eq!(
        h.call("settings_get_onboarding_purpose", json!({}))
            .unwrap(),
        Value::Null
    );
}

#[test]
fn changing_the_language_tells_every_window() {
    let dir = tempfile::tempdir().unwrap();
    let h = harness(dir.path());
    h.call("settings_set_language", json!({ "language": "en" }))
        .unwrap();
    assert_eq!(
        h.events.lock().unwrap().as_slice(),
        &[(events::LANGUAGE_CHANGED.to_string(), json!("en"))]
    );
}

#[test]
fn a_failed_save_is_a_typed_error_and_nothing_is_announced() {
    let dir = tempfile::tempdir().unwrap();
    // 앱 데이터 폴더 자리에 파일이 있다 — settings.json 을 쓸 수 없다
    let blocked = dir.path().join("app-data");
    std::fs::write(&blocked, "not a dir").unwrap();
    let h = harness(&blocked);
    let err = h
        .call("settings_set_language", json!({ "language": "en" }))
        .unwrap_err();
    assert_eq!(err["code"], "settings-write", "{err}");
    assert!(
        err["detail"].as_str().unwrap().contains("settings.json"),
        "{err}"
    );
    assert!(h.events.lock().unwrap().is_empty());
}

#[test]
fn values_outside_the_contract_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let h = harness(dir.path());
    assert!(
        h.call("settings_set_theme", json!({ "theme": "purple" }))
            .is_err()
    );
    assert!(
        h.call("settings_set_language", json!({ "language": "fr" }))
            .is_err()
    );
    // 거절된 값은 저장되지 않는다
    assert_eq!(h.call("settings_get_language", json!({})).unwrap(), "ko");
}

// 첫 탭을 고르는 값 — "시작하기를 끝냈다" 기록은 webview 에 남으니, 고른 보관함이 실제로 있는지는 Rust 가 알려 준다
#[test]
fn boot_says_whether_the_chosen_vault_folder_is_there() {
    let dir = tempfile::tempdir().unwrap();
    let vault = tempfile::tempdir().unwrap();
    let store = SettingsStore::new(dir.path());
    let boot = |store: SettingsStore| AppState::new(store, AppInfo::current("0"), |_, _| {}).boot();
    assert!(!boot(SettingsStore::new(dir.path())).has_vault);
    store.update(|s| s.open_vault_dir(vault.path())).unwrap();
    assert!(boot(SettingsStore::new(dir.path())).has_vault);
    let gone = vault.path().to_path_buf();
    drop(vault);
    assert!(!gone.exists());
    assert!(!boot(store).has_vault);
}

#[test]
fn boot_script_carries_saved_values_as_json() {
    let dir = tempfile::tempdir().unwrap();
    let store = SettingsStore::new(dir.path());
    store.update(|s| s.set_theme(Theme::Dark)).unwrap();
    let script = AppState::new(store, AppInfo::current("0"), |_, _| {}).boot_script();
    let expected = format!(
        r#"{{"theme":"dark","language":"ko","vaultOrigin":"{}","hasVault":false}}"#,
        doki_lib::state::vault_origin()
    );
    assert!(script.contains(&expected), "{script}");
    // 이 OS 의 webview 가 커스텀 프로토콜을 서빙하는 꼴 — Windows 는 http://<scheme>.localhost
    let origin = if cfg!(windows) {
        "http://vault.localhost"
    } else {
        "vault://localhost"
    };
    assert_eq!(doki_lib::state::vault_origin(), origin);
    assert!(script.contains("__DOKI_BOOT__"), "{script}");
}
