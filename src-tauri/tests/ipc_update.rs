//! 앱 업데이트 명령(updateGetState·updateCheck·updateInstall)을 이름·인자로 불러 본다(AC-49).
//! 업데이트 서버·설치는 주입한 가짜 포트가 기록으로 대신하고, 실제 포트는 127.0.0.1 가짜 피드로 확인만 한다.
//! ui-hangul-ignore: 테스트 주석

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use doki_lib::update::{UpdateInfo, UpdaterPort};
use doki_lib::{AppInfo, AppState, events, specta_builder};
use doki_settings::SettingsStore;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Manager, WebviewWindow, WebviewWindowBuilder};

/// 가짜 포트 — 부른 순서를 남기고, 답은 미리 정한 대로 한 번씩 꺼내 준다
#[derive(Default)]
struct Fake {
    checks: Mutex<VecDeque<Result<Option<UpdateInfo>, String>>>,
    /// 받는 동안 알릴 진행률들, 또는 오류
    downloads: Mutex<VecDeque<Result<Vec<f64>, String>>>,
    installs: Mutex<VecDeque<Result<(), String>>>,
    calls: Mutex<Vec<&'static str>>,
}

impl Fake {
    fn calls(&self) -> Vec<&'static str> {
        self.calls.lock().unwrap().clone()
    }
}

impl UpdaterPort for Fake {
    fn check(&self) -> Result<Option<UpdateInfo>, String> {
        self.calls.lock().unwrap().push("check");
        self.checks.lock().unwrap().pop_front().unwrap_or(Ok(None))
    }
    fn download(&self, progress: &mut dyn FnMut(f64)) -> Result<(), String> {
        self.calls.lock().unwrap().push("download");
        let steps = self
            .downloads
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Ok(vec![]))?;
        steps.into_iter().for_each(progress);
        Ok(())
    }
    fn install(&self) -> Result<(), String> {
        self.calls.lock().unwrap().push("install");
        self.installs.lock().unwrap().pop_front().unwrap_or(Ok(()))
    }
    fn restart(&self) {
        self.calls.lock().unwrap().push("restart");
    }
}

type Events = Arc<Mutex<Vec<(String, Value)>>>;

struct Harness {
    _app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    events: Events,
    fake: Arc<Fake>,
    state_handle: tauri::AppHandle<MockRuntime>,
    _data: tempfile::TempDir,
}

fn harness(fake: Option<Arc<Fake>>) -> Harness {
    let data = tempfile::tempdir().unwrap();
    let events: Events = Arc::default();
    let seen = events.clone();
    let port = fake.clone().unwrap_or_default();
    let state = AppState::new(
        SettingsStore::new(data.path()),
        AppInfo::current("0"),
        move |event, payload| seen.lock().unwrap().push((event.to_string(), payload)),
    )
    .with_updater(fake.map(|f| f as Arc<dyn UpdaterPort>));
    let app = mock_builder()
        .manage(state)
        .invoke_handler(specta_builder::<MockRuntime>().invoke_handler())
        .build(mock_context(noop_assets()))
        .expect("mock app");
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .expect("main window");
    let state_handle = app.handle().clone();
    Harness {
        _app: app,
        window,
        events,
        fake: port,
        state_handle,
        _data: data,
    }
}

impl Harness {
    fn call(&self, cmd: &str) -> Result<Value, Value> {
        get_ipc_response(
            &self.window,
            InvokeRequest {
                cmd: cmd.into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: doki_lib::nav::APP_ORIGIN.parse().unwrap(),
                body: InvokeBody::Json(json!({})),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
        .map(|body| body.deserialize::<Value>().unwrap())
    }

    /// 지금까지 알린 상태들 — 이벤트 이름이 맞는지도 같이 본다
    fn states(&self) -> Vec<Value> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .map(|(name, payload)| {
                assert_eq!(name, events::UPDATE_CHANGED);
                payload.clone()
            })
            .collect()
    }

    /// 설치는 다른 스레드에서 돈다 — 기록이 맞을 때까지 잠깐 기다린다
    fn wait_calls(&self, want: &[&'static str]) {
        let until = Instant::now() + Duration::from_secs(5);
        while self.fake.calls() != want {
            assert!(
                Instant::now() < until,
                "calls {:?}, want {want:?}",
                self.fake.calls()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn found(version: &str) -> Result<Option<UpdateInfo>, String> {
    Ok(Some(UpdateInfo {
        version: version.into(),
    }))
}

fn fake_with(
    checks: Vec<Result<Option<UpdateInfo>, String>>,
    downloads: Vec<Result<Vec<f64>, String>>,
) -> Arc<Fake> {
    let fake = Fake::default();
    *fake.checks.lock().unwrap() = checks.into();
    *fake.downloads.lock().unwrap() = downloads.into();
    Arc::new(fake)
}

#[test]
fn an_app_without_updates_reports_off_and_ignores_everything() {
    let h = harness(None);
    assert_eq!(h.call("update_get_state").unwrap(), json!({"kind": "off"}));
    assert_eq!(h.call("update_check").unwrap(), Value::Null);
    assert_eq!(h.call("update_install").unwrap(), json!(false));
    assert!(h.states().is_empty());
    assert_eq!(h.call("update_get_state").unwrap(), json!({"kind": "off"}));
}

#[test]
fn a_fresh_enabled_app_is_idle() {
    let h = harness(Some(fake_with(vec![], vec![])));
    assert_eq!(h.call("update_get_state").unwrap(), json!({"kind": "idle"}));
}

#[test]
fn no_new_version_goes_checking_then_latest() {
    let h = harness(Some(fake_with(vec![Ok(None)], vec![])));
    h.call("update_check").unwrap();
    assert_eq!(
        h.states(),
        vec![json!({"kind": "checking"}), json!({"kind": "latest"})]
    );
    assert_eq!(
        h.call("update_get_state").unwrap(),
        json!({"kind": "latest"})
    );
    assert_eq!(h.fake.calls(), vec!["check"]);
}

#[test]
fn a_new_version_downloads_with_rounded_progress_and_becomes_ready() {
    let h = harness(Some(fake_with(
        vec![found("0.2.0")],
        vec![Ok(vec![33.4, 120.0, 100.0])],
    )));
    h.call("update_check").unwrap();
    assert_eq!(
        h.states(),
        vec![
            json!({"kind": "checking"}),
            json!({"kind": "downloading", "version": "0.2.0", "percent": 0}),
            json!({"kind": "downloading", "version": "0.2.0", "percent": 33}),
            json!({"kind": "downloading", "version": "0.2.0", "percent": 100}),
            json!({"kind": "ready", "version": "0.2.0"}),
        ]
    );
    assert_eq!(h.fake.calls(), vec!["check", "download"]);
}

#[test]
fn a_ready_update_is_not_checked_again() {
    let h = harness(Some(fake_with(vec![found("0.2.0")], vec![Ok(vec![])])));
    h.call("update_check").unwrap();
    let seen = h.states().len();
    h.call("update_check").unwrap();
    assert_eq!(h.fake.calls(), vec!["check", "download"]);
    assert_eq!(h.states().len(), seen);
}

#[test]
fn a_feed_that_cannot_be_read_leaves_a_failed_state_and_the_app_alive() {
    let h = harness(Some(fake_with(
        vec![Err("net::ERR_INTERNET_DISCONNECTED".into()), Ok(None)],
        vec![],
    )));
    // 명령은 실패해도 Ok — 상태가 알린다
    h.call("update_check").unwrap();
    let failed = json!({
        "kind": "failed", "during": "check", "detail": "net::ERR_INTERNET_DISCONNECTED"
    });
    assert_eq!(
        h.states(),
        vec![json!({"kind": "checking"}), failed.clone()]
    );
    assert_eq!(h.call("update_get_state").unwrap(), failed);
    // 앱이 살아 있다 — 다른 명령이 그대로 답하고, 다음 확인이 다시 시도된다
    assert!(h.state_handle.try_state::<AppState>().is_some());
    h.call("update_check").unwrap();
    assert_eq!(
        h.call("update_get_state").unwrap(),
        json!({"kind": "latest"})
    );
    assert_eq!(h.fake.calls(), vec!["check", "check"]);
}

#[test]
fn a_download_failure_is_a_check_failure() {
    let h = harness(Some(fake_with(
        vec![found("0.2.0")],
        vec![Err("signature mismatch".into())],
    )));
    h.call("update_check").unwrap();
    assert_eq!(
        h.call("update_get_state").unwrap(),
        json!({"kind": "failed", "during": "check", "detail": "signature mismatch"})
    );
}

#[test]
fn install_before_ready_is_refused() {
    let h = harness(Some(fake_with(vec![Ok(None)], vec![])));
    h.call("update_check").unwrap();
    assert_eq!(h.call("update_install").unwrap(), json!(false));
    assert_eq!(h.fake.calls(), vec!["check"]);
}

#[test]
fn install_marks_the_app_quitting_installs_and_restarts() {
    let h = harness(Some(fake_with(vec![found("0.2.0")], vec![Ok(vec![])])));
    h.call("update_check").unwrap();
    let state = h.state_handle.state::<AppState>();
    assert!(!state.is_quitting());
    assert_eq!(h.call("update_install").unwrap(), json!(true));
    // 설정 칸과 사이드바가 따로 눌러도 설치는 한 번이다
    assert_eq!(h.call("update_install").unwrap(), json!(false));
    h.wait_calls(&["check", "download", "install", "restart"]);
    assert!(state.is_quitting());
}

#[test]
fn a_failed_install_lifts_the_quit_and_can_be_retried() {
    let fake = fake_with(vec![found("0.2.0")], vec![Ok(vec![])]);
    *fake.installs.lock().unwrap() = VecDeque::from([Err("EACCES".into()), Ok(())]);
    let h = harness(Some(fake));
    h.call("update_check").unwrap();
    assert_eq!(h.call("update_install").unwrap(), json!(true));
    h.wait_calls(&["check", "download", "install"]);
    let failed = json!({"kind": "failed", "during": "install", "detail": "EACCES"});
    let until = Instant::now() + Duration::from_secs(5);
    while h.call("update_get_state").unwrap() != failed {
        assert!(Instant::now() < until, "never failed");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!h.state_handle.state::<AppState>().is_quitting());
    // 받아 둔 파일로 다시 시도한다
    assert_eq!(h.call("update_install").unwrap(), json!(true));
    h.wait_calls(&["check", "download", "install", "install", "restart"]);
}

/// latest.json 한 장을 내주는 127.0.0.1 서버 — 요청 한 번에 답 한 번, 열린 포트 주소를 돌려준다
fn serve_feed(body: String) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let head = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(body.as_bytes());
        }
    });
    format!("http://{addr}/latest.json")
}

/// 이 PC 의 업데이트 대상 이름 — 플러그인이 latest.json 에서 찾는 키
fn target_key() -> String {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    };
    format!("{os}-{}", std::env::consts::ARCH)
}

fn real_port_check(feed_body: String) -> Result<Option<UpdateInfo>, String> {
    let url = serve_feed(feed_body);
    // 플러그인 설정(공개 키·주소)은 tauri.conf.json 자리 — 시험 앱엔 없으니 같은 모양으로 채운다
    let mut context = mock_context(noop_assets());
    context.config_mut().plugins.0.insert(
        "updater".into(),
        json!({
            "pubkey": "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDMyNDJCMTdDNEZBRjY2QjAKUldTd1pxOVBmTEZDTXFyRWx1TGE4dEg1dUtpSjgvSWNkZW0rSTJjSGREQzlTS2RpRmV3NXlmRWEK",
            "endpoints": ["http://127.0.0.1:1/unused.json"]
        }),
    );
    let app = mock_builder()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .build(context)
        .expect("mock app");
    let port = doki_lib::update::TauriUpdater::new(app.handle().clone())
        .with_feed(&url)
        .unwrap();
    port.check()
}

#[test]
fn the_real_port_finds_a_newer_version_in_a_local_feed() {
    let feed = json!({
        "version": "99.0.0",
        "notes": "x",
        "pub_date": "2026-01-01T00:00:00Z",
        "platforms": {
            target_key(): {"signature": "c2ln", "url": "http://127.0.0.1:9/doki.tar.gz"}
        }
    })
    .to_string();
    assert_eq!(
        real_port_check(feed).unwrap(),
        Some(UpdateInfo {
            version: "99.0.0".into()
        })
    );
}

#[test]
fn the_real_port_reports_no_update_for_an_older_feed_and_an_error_for_a_broken_one() {
    let older = json!({
        "version": "0.0.1",
        "platforms": {target_key(): {"signature": "c2ln", "url": "http://127.0.0.1:9/a.tar.gz"}}
    })
    .to_string();
    assert_eq!(real_port_check(older).unwrap(), None);
    assert!(real_port_check("not json".into()).is_err());
}
