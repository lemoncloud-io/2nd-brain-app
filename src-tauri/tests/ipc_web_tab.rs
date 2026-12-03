//! 웹 탭 명령(webEnsure·webNavigate·webSetBounds·webClose·webClip·webCapture…)을 이름·인자로 불러 본다(s29).
//! 실제 webview 대신 가짜 `WebPort` 가 기록한다 — http(s) 밖 주소·잘못된 탭 id·자리, 한 창에 보이는 view 하나,
//! 담기 상한·겹침, 새 창·파일 받기 넘김(숨은 탭·1초), 웹 탭 webview 에서 앱 명령 거절.
//! 자식 webview 를 만드는 `TauriWebPort` 는 mock runtime 으로 본다(생성·앱 창 찾기·거절). 페이지 이벤트는 실 webview 스모크가 본다.
//! ui-hangul-ignore: 테스트 — 기대하는 글

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use doki_clip::service::MAX_PAGE_BYTES;
use doki_git::{Git, GitRuntime, host_target};
use doki_lib::opener::OpenRequest;
use doki_lib::web::TauriWebPort;
use doki_lib::{AppInfo, AppState};
use doki_settings::SettingsStore;
use doki_web::policy::Rect;
use doki_web::tabs::{PageRead, WebPort};
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponse};
use tauri::test::{INVOKE_KEY, MockRuntime, mock_builder, mock_context, noop_assets};
use tauri::webview::InvokeRequest;
use tauri::{App, Manager, Url, Webview, WebviewWindow, WebviewWindowBuilder};

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 부른 것을 적고, 담기 읽기는 정해 둔 답(또는 풀어 줄 때까지 멈춤)을 낸다
#[derive(Default)]
struct FakePort {
    calls: Mutex<Vec<String>>,
    reads: Mutex<VecDeque<PageRead>>,
    /// 읽기 시작을 알린다(있으면 `release` 가 올 때까지 멈춘다)
    entered: Mutex<Option<Sender<()>>>,
    release: Mutex<Option<Receiver<()>>>,
}

impl FakePort {
    fn calls(&self) -> Vec<String> {
        std::mem::take(&mut *lock(&self.calls))
    }
    fn log(&self, line: String) {
        lock(&self.calls).push(line);
    }
}

impl WebPort for FakePort {
    fn create(&self, tab: &str, url: &Url) -> Result<(), String> {
        self.log(format!("create {tab} {url}"));
        Ok(())
    }
    fn load(&self, tab: &str, url: &Url) -> Result<(), String> {
        self.log(format!("load {tab} {url}"));
        Ok(())
    }
    fn place(&self, tab: &str, rect: Option<Rect>) {
        let at = rect.map_or("hide".to_string(), |r| {
            format!("{},{},{},{}", r.x, r.y, r.width, r.height)
        });
        self.log(format!("place {tab} {at}"));
    }
    fn destroy(&self, tab: &str) {
        self.log(format!("destroy {tab}"));
    }
    fn go_back(&self, tab: &str) {
        self.log(format!("back {tab}"));
    }
    fn go_forward(&self, tab: &str) {
        self.log(format!("forward {tab}"));
    }
    fn reload(&self, tab: &str) {
        self.log(format!("reload {tab}"));
    }
    fn stop(&self, tab: &str) {
        self.log(format!("stop {tab}"));
    }
    fn read_html(&self, tab: &str, max_chars: u64) -> PageRead {
        self.log(format!("read {tab} {max_chars}"));
        if let Some(entered) = lock(&self.entered).as_ref() {
            let _ = entered.send(());
        }
        if let Some(release) = lock(&self.release).as_ref() {
            let _ = release.recv_timeout(Duration::from_secs(10));
        }
        lock(&self.reads)
            .pop_front()
            .unwrap_or(PageRead::Unreadable)
    }
    fn capture(&self, tab: &str) -> Option<Vec<u8>> {
        self.log(format!("capture {tab}"));
        (tab == "1").then(|| vec![0x89, b'P', b'N', b'G'])
    }
}

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources/git")
        .join(host_target());
    let empty = std::env::temp_dir().join("doki-ipc-web-empty.gitconfig");
    fs::write(&empty, "").unwrap();
    let mut base: BTreeMap<String, String> = std::env::vars().collect();
    base.retain(|k, _| !k.starts_with("GIT_"));
    for key in ["GIT_CONFIG_GLOBAL", "GIT_CONFIG_SYSTEM"] {
        base.insert(key.into(), empty.to_string_lossy().into_owned());
    }
    Git::new(
        GitRuntime::from_root(root).expect("run node scripts/fetch-git.mjs"),
        base.into_iter().collect(),
    )
    .unwrap()
}

fn full_vault(vault: &Path) {
    let skeleton = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../resources/vault-kit/projects/doki-app/vault-skeleton");
    doki_vault::create_vault(&git(), vault, &skeleton, None).expect("create vault");
}

struct Harness {
    app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    port: Arc<FakePort>,
    events: Arc<Mutex<Vec<(String, Value)>>>,
    opened: Arc<Mutex<Vec<OpenRequest>>>,
    clock: Arc<Mutex<Duration>>,
    _tmp: tempfile::TempDir,
}

impl Harness {
    /// `vault` 가 true 면 뼈대 보관함을 열어 둔다
    fn new(vault: bool) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let (data, dir) = (root.join("data"), root.join("vault"));
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&dir).unwrap();
        if vault {
            full_vault(&dir);
        }
        let port = Arc::new(FakePort::default());
        let events: Arc<Mutex<Vec<(String, Value)>>> = Arc::default();
        let opened: Arc<Mutex<Vec<OpenRequest>>> = Arc::default();
        let clock: Arc<Mutex<Duration>> = Arc::default();
        let (seen, sink, ticks) = (events.clone(), opened.clone(), clock.clone());
        let start = Instant::now();
        let state = AppState::new(
            SettingsStore::new(&data),
            AppInfo::current("0"),
            move |event, payload| lock(&seen).push((event.to_string(), payload)),
        )
        .with_git(Some(git()))
        .with_folder_picker(move || vault.then(|| dir.clone()))
        .with_opener(move |req| {
            lock(&sink).push(req);
            Ok(())
        })
        .with_web(port.clone(), Arc::new(move || start + *lock(&ticks)));
        let app = mock_builder()
            .manage(state)
            .invoke_handler(doki_lib::app_invoke_handler::<MockRuntime>())
            .build(mock_context(noop_assets()))
            .expect("mock app");
        let window = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("main window");
        let h = Self {
            app,
            window,
            port,
            events,
            opened,
            clock,
            _tmp: tmp,
        };
        if vault {
            h.call("vault_open", json!({})).expect("open vault");
        }
        h
    }

    fn state(&self) -> tauri::State<'_, AppState> {
        self.app.state::<AppState>()
    }

    fn call(&self, cmd: &str, args: Value) -> Result<Value, Value> {
        invoke_on(self.window.as_ref(), cmd, args)
    }

    fn ok(&self, cmd: &str, args: Value) -> Value {
        self.call(cmd, args)
            .unwrap_or_else(|err| panic!("{cmd} rejected: {err:?}"))
    }

    fn advance(&self, by: Duration) {
        *lock(&self.clock) += by;
    }

    fn taken_events(&self, name: &str) -> Vec<Value> {
        let mut all = lock(&self.events);
        let mine = all
            .iter()
            .filter(|(event, _)| event == name)
            .map(|(_, v)| v.clone())
            .collect();
        all.retain(|(event, _)| event != name);
        mine
    }
}

fn invoke_on(webview: &Webview<MockRuntime>, cmd: &str, args: Value) -> Result<Value, Value> {
    let (tx, rx) = channel();
    webview.clone().on_message(
        InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: doki_lib::nav::APP_ORIGIN.parse().unwrap(),
            body: InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        },
        Box::new(move |_window, _cmd, response, _callback, _error| {
            tx.send(response).unwrap();
        }),
    );
    match rx.recv().expect("no response") {
        InvokeResponse::Ok(body) => Ok(body.deserialize::<Value>().unwrap()),
        InvokeResponse::Err(err) => Err(err.0),
    }
}

fn rect(x: f64) -> Value {
    json!({ "x": x, "y": 2.0, "width": 300.0, "height": 200.0 })
}

#[test]
fn addresses_outside_http_and_https_never_make_a_view() {
    let h = Harness::new(false);
    for url in [
        "file:///etc/hosts",
        "javascript:alert(1)",
        "vault://localhost/wiki/a.md",
        "tauri://localhost/",
        "data:text/html,hi",
        "ipc://localhost/x",
        "not a url",
        "",
    ] {
        assert_eq!(
            h.ok("web_ensure", json!({ "tabId": "1", "url": url })),
            Value::Null,
            "{url}"
        );
        assert_eq!(
            h.ok("web_navigate", json!({ "tabId": "1", "url": url })),
            json!(false),
            "{url}"
        );
    }
    assert!(h.port.calls().is_empty());

    h.ok(
        "web_ensure",
        json!({ "tabId": "1", "url": "https://example.com/" }),
    );
    h.ok(
        "web_ensure",
        json!({ "tabId": "1", "url": "https://other.example/" }),
    );
    assert_eq!(h.port.calls(), ["create 1 https://example.com/"]);
    assert_eq!(
        h.ok(
            "web_navigate",
            json!({ "tabId": "1", "url": "http://other.example/x" })
        ),
        json!(true)
    );
    // 이미 있는 탭이 http(s) 밖으로 옮겨 가려 해도 거절한다
    assert_eq!(
        h.ok(
            "web_navigate",
            json!({ "tabId": "1", "url": "file:///etc/hosts" })
        ),
        json!(false)
    );
    assert_eq!(h.port.calls(), ["load 1 http://other.example/x"]);
}

#[test]
fn bad_tab_ids_and_rects_are_ignored() {
    let h = Harness::new(false);
    let long = "x".repeat(65);
    for id in ["", long.as_str()] {
        h.ok(
            "web_ensure",
            json!({ "tabId": id, "url": "https://example.com/" }),
        );
        assert_eq!(
            h.ok(
                "web_navigate",
                json!({ "tabId": id, "url": "https://example.com/" })
            ),
            json!(false)
        );
        h.ok("web_set_bounds", json!({ "tabId": id, "rect": rect(1.0) }));
        for cmd in [
            "web_close",
            "web_back",
            "web_forward",
            "web_reload",
            "web_stop",
        ] {
            h.ok(cmd, json!({ "tabId": id }));
        }
        assert_eq!(h.ok("web_capture", json!({ "tabId": id })), Value::Null);
    }
    assert!(h.port.calls().is_empty());

    h.ok(
        "web_ensure",
        json!({ "tabId": "1", "url": "https://example.com/" }),
    );
    h.port.calls();
    // 음수 크기는 화면에 쓸 수 없다 — 아무 일도 없고, 없는 탭에 대한 명령도 그렇다
    h.ok(
        "web_set_bounds",
        json!({ "tabId": "1", "rect": { "x": 0.0, "y": 0.0, "width": -1.0, "height": 5.0 } }),
    );
    for cmd in [
        "web_close",
        "web_back",
        "web_forward",
        "web_reload",
        "web_stop",
    ] {
        h.ok(cmd, json!({ "tabId": "ghost" }));
    }
    assert!(h.port.calls().is_empty());
    assert!(!h.state().web().is_visible("1"));
}

#[test]
fn the_first_rect_comes_before_the_view_and_only_one_view_shows() {
    let h = Harness::new(false);
    // 렌더러는 자리를 만들기보다 먼저 보낸다 — 만들어질 때 그 자리에 붙는다
    h.ok("web_set_bounds", json!({ "tabId": "1", "rect": rect(5.0) }));
    assert!(h.port.calls().is_empty());
    h.ok(
        "web_ensure",
        json!({ "tabId": "1", "url": "https://a.example/" }),
    );
    assert_eq!(
        h.port.calls(),
        ["create 1 https://a.example/", "place 1 5,2,300,200"]
    );
    h.ok(
        "web_ensure",
        json!({ "tabId": "2", "url": "https://b.example/" }),
    );
    h.port.calls();
    // 한 창에 보이는 웹 view 는 하나 — 다른 탭의 것은 숨고, null 은 숨긴다
    h.ok("web_set_bounds", json!({ "tabId": "2", "rect": rect(9.0) }));
    assert_eq!(h.port.calls(), ["place 1 hide", "place 2 9,2,300,200"]);
    h.ok("web_set_bounds", json!({ "tabId": "2", "rect": null }));
    assert_eq!(h.port.calls(), ["place 2 hide"]);
    h.ok("web_close", json!({ "tabId": "1" }));
    assert_eq!(h.port.calls(), ["destroy 1"]);
}

#[test]
fn history_and_reload_commands_reach_the_view() {
    let h = Harness::new(false);
    h.ok(
        "web_ensure",
        json!({ "tabId": "1", "url": "https://a.example/" }),
    );
    h.port.calls();
    for (cmd, line) in [
        ("web_back", "back 1"),
        ("web_forward", "forward 1"),
        ("web_reload", "reload 1"),
        ("web_stop", "stop 1"),
    ] {
        h.ok(cmd, json!({ "tabId": "1" }));
        assert_eq!(h.port.calls(), [line]);
    }
}

#[test]
fn capture_is_a_png_data_url_or_null() {
    let h = Harness::new(false);
    h.ok(
        "web_ensure",
        json!({ "tabId": "1", "url": "https://a.example/" }),
    );
    h.ok(
        "web_ensure",
        json!({ "tabId": "2", "url": "https://b.example/" }),
    );
    assert_eq!(
        h.ok("web_capture", json!({ "tabId": "1" })),
        json!("data:image/png;base64,iVBORw==")
    );
    assert_eq!(h.ok("web_capture", json!({ "tabId": "2" })), Value::Null);
    assert_eq!(
        h.ok("web_capture", json!({ "tabId": "ghost" })),
        Value::Null
    );
}

fn added_text(outcome: &Value) -> String {
    assert_eq!(outcome["status"], "added", "{outcome}");
    fs::read_to_string(outcome["path"].as_str().unwrap()).unwrap()
}

fn refused(kind: Value) -> Value {
    json!({ "status": "refused", "reason": kind })
}

fn page(html: String) -> PageRead {
    PageRead::Html {
        url: "https://example.com/page".into(),
        html,
    }
}

#[test]
fn clip_writes_the_rendered_page_and_refuses_what_cannot_be_read() {
    let h = Harness::new(true);
    h.ok(
        "web_ensure",
        json!({ "tabId": "1", "url": "https://example.com/page" }),
    );
    h.port.calls();
    lock(&h.port.reads).push_back(page(
        "<html><head><title>그려진 글</title></head><body><p>본문 한 줄</p></body></html>".into(),
    ));
    let outcome = h.ok("web_clip", json!({ "tabId": "1" }));
    let text = added_text(&outcome);
    assert!(
        text.contains("title: 그려진 글") && text.contains("source: https://example.com/page"),
        "{text}"
    );
    assert!(text.contains("본문 한 줄"), "{text}");
    // 페이지 안에서 글자 수를 재도록 상한을 넘겨 준다
    assert_eq!(h.port.calls(), [format!("read 1 {MAX_PAGE_BYTES}")]);

    for (read, kind) in [
        (
            PageRead::TooBig,
            json!({ "kind": "page-too-big", "megabytes": 10 }),
        ),
        (PageRead::Unreadable, json!({ "kind": "page-unreadable" })),
        (PageRead::Gone, json!({ "kind": "page-unreadable" })),
    ] {
        lock(&h.port.reads).push_back(read);
        assert_eq!(h.ok("web_clip", json!({ "tabId": "1" })), refused(kind));
    }
    // 탭이 없으면 읽지 않고 거절한다
    h.port.calls();
    assert_eq!(
        h.ok("web_clip", json!({ "tabId": "ghost" })),
        refused(json!({ "kind": "page-unreadable" }))
    );
    assert_eq!(
        h.ok("web_clip", json!({ "tabId": "" })),
        refused(json!({ "kind": "page-unreadable" }))
    );
    assert!(h.port.calls().is_empty());
}

#[test]
fn clip_limit_is_ten_megabytes_of_html_inclusive() {
    let h = Harness::new(true);
    h.ok(
        "web_ensure",
        json!({ "tabId": "1", "url": "https://example.com/page" }),
    );
    let sized = |bytes: usize| {
        let head = "<html><head><title>크기</title></head><body><p>본문</p><!--";
        let tail = "--></body></html>";
        format!(
            "{head}{}{tail}",
            "a".repeat(bytes - head.len() - tail.len())
        )
    };
    let limit = MAX_PAGE_BYTES as usize;
    lock(&h.port.reads).push_back(page(sized(limit + 1)));
    assert_eq!(
        h.ok("web_clip", json!({ "tabId": "1" })),
        refused(json!({ "kind": "page-too-big", "megabytes": 10 }))
    );
    lock(&h.port.reads).push_back(page(sized(limit)));
    let outcome = h.ok("web_clip", json!({ "tabId": "1" }));
    assert_eq!(outcome["status"], "added", "{outcome}");
}

#[test]
fn clip_without_a_vault_is_refused_before_reading_the_page() {
    let h = Harness::new(false);
    h.ok(
        "web_ensure",
        json!({ "tabId": "1", "url": "https://example.com/" }),
    );
    h.port.calls();
    assert_eq!(
        h.ok("web_clip", json!({ "tabId": "1" })),
        refused(json!({ "kind": "no-vault" }))
    );
    assert!(h.port.calls().is_empty());
}

#[test]
fn a_second_clip_of_the_same_tab_while_one_runs_is_refused() {
    let h = Harness::new(true);
    let view = h.window.as_ref().clone();
    for tab in ["1", "2"] {
        h.ok(
            "web_ensure",
            json!({ "tabId": tab, "url": "https://example.com/page" }),
        );
    }
    h.port.calls();
    let (entered_tx, entered_rx) = channel();
    let (release_tx, release_rx) = channel();
    *lock(&h.port.entered) = Some(entered_tx);
    *lock(&h.port.release) = Some(release_rx);
    lock(&h.port.reads).push_back(page("<html><body><p>첫째</p></body></html>".into()));

    let first = {
        let view = view.clone();
        std::thread::spawn(move || invoke_on(&view, "web_clip", json!({ "tabId": "1" })).unwrap())
    };
    entered_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("the first clip is reading");
    // 같은 탭은 겹치지 않는다
    assert_eq!(
        h.ok("web_clip", json!({ "tabId": "1" })),
        refused(json!({ "kind": "page-saving" }))
    );
    // 다른 탭은 막지 않는다(읽는 곳에서 멈추므로 풀어 주고 본다)
    lock(&h.port.reads).push_back(page("<html><body><p>둘째</p></body></html>".into()));
    let second =
        std::thread::spawn(move || invoke_on(&view, "web_clip", json!({ "tabId": "2" })).unwrap());
    entered_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("the other tab is not blocked");
    release_tx.send(()).unwrap();
    release_tx.send(()).unwrap();
    assert_eq!(first.join().unwrap()["status"], "added");
    assert_eq!(second.join().unwrap()["status"], "added");

    // 끝나면 풀린다
    *lock(&h.port.release) = None;
    lock(&h.port.reads).push_back(page("<html><body><p>셋째</p></body></html>".into()));
    assert_eq!(h.ok("web_clip", json!({ "tabId": "1" }))["status"], "added");
}

fn visible_tab(h: &Harness, tab: &str) {
    h.ok(
        "web_ensure",
        json!({ "tabId": tab, "url": "https://example.com/" }),
    );
    h.ok("web_set_bounds", json!({ "tabId": tab, "rect": rect(1.0) }));
}

#[test]
fn new_windows_become_open_requests_only_from_a_visible_tab_once_a_second() {
    let h = Harness::new(false);
    visible_tab(&h, "1");
    h.ok(
        "web_ensure",
        json!({ "tabId": "2", "url": "https://hidden.example/" }),
    );
    // 숨은 탭의 페이지가 여는 창은 사용자가 누른 것이 아니다
    h.state().web_new_window("2", "https://popup.example/");
    assert!(h.taken_events("web:open-request").is_empty());
    // http(s) 밖은 간격도 쓰지 않고 거절한다
    for bad in [
        "javascript:alert(1)",
        "file:///etc/hosts",
        "vault://localhost/a",
    ] {
        h.state().web_new_window("1", bad);
    }
    assert!(h.taken_events("web:open-request").is_empty());

    h.state().web_new_window("1", "https://popup.example/a");
    assert_eq!(
        h.taken_events("web:open-request"),
        [json!("https://popup.example/a")]
    );
    h.advance(Duration::from_millis(999));
    h.state().web_new_window("1", "https://popup.example/b");
    assert!(h.taken_events("web:open-request").is_empty());
    h.advance(Duration::from_millis(1));
    h.state().web_new_window("1", "https://popup.example/c");
    assert_eq!(
        h.taken_events("web:open-request"),
        [json!("https://popup.example/c")]
    );
    // 앱 안에서 창을 열지 않는다 — 브라우저로도 넘기지 않는다
    assert!(lock(&h.opened).is_empty());
}

#[test]
fn downloads_go_to_the_default_browser_under_the_same_hand_off_rule() {
    let h = Harness::new(false);
    visible_tab(&h, "1");
    h.ok(
        "web_ensure",
        json!({ "tabId": "2", "url": "https://hidden.example/" }),
    );
    h.state().web_download("2", "https://files.example/a.zip");
    h.state().web_download("1", "file:///etc/passwd");
    assert!(lock(&h.opened).is_empty());

    h.state().web_download("1", "https://files.example/a.zip");
    h.state().web_download("1", "https://files.example/b.zip");
    assert_eq!(
        std::mem::take(&mut *lock(&h.opened)),
        [OpenRequest::Url("https://files.example/a.zip".into())]
    );
    h.advance(Duration::from_secs(1));
    h.state().web_download("1", "https://files.example/b.zip");
    assert_eq!(
        std::mem::take(&mut *lock(&h.opened)),
        [OpenRequest::Url("https://files.example/b.zip".into())]
    );
    // 새 창과 파일 받기는 같은 간격을 나눠 쓴다
    h.state().web_new_window("1", "https://popup.example/");
    assert!(h.taken_events("web:open-request").is_empty());
}

#[test]
fn page_events_reach_the_screen_as_web_state() {
    let h = Harness::new(false);
    h.ok(
        "web_ensure",
        json!({ "tabId": "1", "url": "https://a.example/" }),
    );
    h.state().web().page_started("1", "https://a.example/");
    h.state().web().title_changed("1", "A");
    let seen = h.taken_events("web:state");
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[1]["tabId"], "1");
    assert_eq!(seen[1]["title"], "A");
    assert_eq!(seen[1]["loading"], true);
    assert_eq!(seen[1]["error"], Value::Null);
}

#[test]
fn child_webviews_keep_the_app_window_findable_and_cannot_call_app_commands() {
    let tmp = tempfile::tempdir().unwrap();
    let state = AppState::new(
        SettingsStore::new(tmp.path()),
        AppInfo::current("0"),
        |_, _| {},
    );
    let app = mock_builder()
        .invoke_handler(doki_lib::app_invoke_handler::<MockRuntime>())
        .build(mock_context(noop_assets()))
        .expect("mock app");
    let state = state.with_web(
        Arc::new(TauriWebPort::new(app.handle().clone())),
        Arc::new(Instant::now),
    );
    app.manage(state);
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .expect("main window");
    assert!(app.get_webview_window("main").is_some());

    let state = app.state::<AppState>();
    let web = state.web();
    web.ensure("1", "https://example.com/");
    web.ensure("bad", "file:///etc/hosts");
    web.ensure("2", "vault://localhost/a.md");

    // 웹 탭이 붙으면 앱 webview 는 그대로 있지만 get_webview_window("main") 은 None 이 된다 — 도우미가 창을 찾는다
    assert!(app.get_webview("main").is_some());
    assert!(app.get_webview_window("main").is_none());
    assert!(doki_lib::window::app_window(app.handle()).is_some());
    assert!(doki_lib::window::app_webview(app.handle()).is_some());
    // http(s) 밖 주소는 webview 를 만들지 않는다
    assert!(app.get_webview("web-1").is_some());
    assert!(app.get_webview("web-bad").is_none());
    assert!(app.get_webview("web-2").is_none());

    // 앱 webview 의 호출은 되고, 웹 탭 webview 의 호출은 거절된다
    assert!(invoke_on(window.as_ref(), "app_get_info", json!({})).is_ok());
    let tab = app.get_webview("web-1").unwrap();
    for cmd in [
        "app_get_info",
        "web_close",
        "clip_url",
        "settings_set_theme",
    ] {
        let err = invoke_on(
            &tab,
            cmd,
            json!({ "tabId": "1", "url": "x", "theme": "dark" }),
        )
        .expect_err(cmd);
        assert!(
            err.to_string().contains("cannot call the app"),
            "{cmd}: {err}"
        );
    }
    assert!(app.get_webview("main").is_some());
}

#[test]
fn the_capability_binds_to_the_app_webview_by_label_not_to_the_whole_window() {
    // 창 라벨로 묶으면 같은 창의 자식 webview(웹 탭)에도 걸린다 — 앱 webview 라벨로 좁힌다.
    // mock runtime 은 capability 를 해석하지 않아 파일 내용으로 본다
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("capabilities/default.json");
    let cap: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(cap["webviews"], json!(["main"]));
    assert!(cap.get("windows").is_none(), "{cap}");
    assert!(cap.get("remote").is_none());
}

/// place 는 느리고(앞선 호출일수록 더 느리다), create 는 오래 걸린다 — 풀 스레드가 뒤섞이는 상황을 만든다
#[derive(Default)]
struct SlowPort {
    placed: Mutex<Vec<String>>,
    calls: Mutex<usize>,
    create_ms: u64,
}

impl WebPort for SlowPort {
    fn create(&self, _tab: &str, _url: &Url) -> Result<(), String> {
        std::thread::sleep(Duration::from_millis(self.create_ms));
        Ok(())
    }
    fn load(&self, _tab: &str, _url: &Url) -> Result<(), String> {
        Ok(())
    }
    fn place(&self, tab: &str, rect: Option<Rect>) {
        let nth = {
            let mut calls = lock(&self.calls);
            *calls += 1;
            *calls
        };
        // 먼저 들어온 호출이 더 오래 잔다 — 순서 잠금이 없으면 나중 호출이 앞질러 끝난다
        std::thread::sleep(Duration::from_millis(60u64.saturating_sub(nth as u64 * 8)));
        let at = rect.map_or("hide".to_string(), |r| format!("{}", r.x));
        lock(&self.placed).push(format!("{tab} {at}"));
    }
    fn destroy(&self, _tab: &str) {}
    fn go_back(&self, _tab: &str) {}
    fn go_forward(&self, _tab: &str) {}
    fn reload(&self, _tab: &str) {}
    fn stop(&self, _tab: &str) {}
    fn read_html(&self, _tab: &str, _max_chars: u64) -> PageRead {
        PageRead::Unreadable
    }
    fn capture(&self, _tab: &str) -> Option<Vec<u8>> {
        None
    }
}

fn slow_tabs(create_ms: u64) -> (Arc<doki_web::tabs::Tabs>, Arc<SlowPort>) {
    let port = Arc::new(SlowPort {
        create_ms,
        ..SlowPort::default()
    });
    let tabs = doki_web::tabs::Tabs::new(port.clone(), Arc::new(|_| {}));
    (Arc::new(tabs), port)
}

fn at(x: f64) -> Rect {
    Rect {
        x,
        y: 0.0,
        width: 100.0,
        height: 100.0,
    }
}

#[test]
fn consecutive_set_bounds_of_one_tab_end_on_the_last_value() {
    let (tabs, port) = slow_tabs(0);
    tabs.ensure("1", "https://a.example/");
    let mut threads = Vec::new();
    for x in 1..=6 {
        let tabs = tabs.clone();
        threads.push(std::thread::spawn(move || {
            tabs.set_bounds("1", Some(at(f64::from(x))), 1.0)
        }));
        // 시작 순서를 고정한다 — 호출 순서가 곧 값 순서다
        std::thread::sleep(Duration::from_millis(5));
    }
    threads.into_iter().for_each(|t| t.join().unwrap());
    let placed = lock(&port.placed).clone();
    let xs: Vec<&str> = placed.iter().map(|p| &p[2..]).collect();
    assert_eq!(xs, ["1", "2", "3", "4", "5", "6"], "{placed:?}");
}

#[test]
fn switching_tabs_never_leaves_two_views_showing() {
    let (tabs, port) = slow_tabs(0);
    tabs.ensure("1", "https://a.example/");
    tabs.ensure("2", "https://b.example/");
    let mut threads = Vec::new();
    for (i, tab) in ["1", "2", "1", "2"].into_iter().enumerate() {
        let tabs = tabs.clone();
        threads.push(std::thread::spawn(move || {
            tabs.set_bounds(tab, Some(at(i as f64)), 1.0)
        }));
        std::thread::sleep(Duration::from_millis(5));
    }
    threads.into_iter().for_each(|t| t.join().unwrap());
    // 기록을 순서대로 되짚어 보이는 view 가 마지막 탭 하나만 남는다
    let mut shown = std::collections::BTreeSet::new();
    for line in lock(&port.placed).iter() {
        let (tab, at) = line.split_once(' ').unwrap();
        if at == "hide" {
            shown.remove(tab);
        } else {
            shown.insert(tab.to_string());
        }
    }
    assert_eq!(shown, ["2".to_string()].into(), "{:?}", lock(&port.placed));
}

#[test]
fn close_all_during_a_slow_create_finishes_in_time() {
    let (tabs, _port) = slow_tabs(300);
    let maker = {
        let tabs = tabs.clone();
        std::thread::spawn(move || tabs.ensure("1", "https://a.example/"))
    };
    std::thread::sleep(Duration::from_millis(50));
    let (tx, rx) = channel();
    let closer = {
        let tabs = tabs.clone();
        std::thread::spawn(move || {
            tabs.close_all();
            let _ = tx.send(());
        })
    };
    rx.recv_timeout(Duration::from_secs(5))
        .expect("close_all did not finish");
    maker.join().unwrap();
    closer.join().unwrap();
}
