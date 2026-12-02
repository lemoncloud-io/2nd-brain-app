//! 보관함 미니앱을 앱 명령·프로토콜로 본다(AC-27) — 예제 앱(test/fixtures/mini-app-hello)을 둔 보관함에서
//! 목록·창 열기, doki-app:// 가 그 창의 앱 dist 안 파일만 내주는지, 미니앱 창에서 부른 앱 명령이 거절되는지.
//! ui-hangul-ignore: 테스트 주석

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use doki_lib::miniapp::{MiniAppWindow, miniapp_response, window_label};
use doki_lib::{AppInfo, AppState, app_invoke_handler, vault_response};
use doki_settings::SettingsStore;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, WebviewWindow, WebviewWindowBuilder};

const APPS: &str = ".doki/apps";

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// 문서·예제 앱·고장 난 앱·다른 앱을 둔 보관함
fn vault(root: &Path) -> PathBuf {
    let vault = root.join("vault");
    fs::create_dir_all(vault.join("wiki")).unwrap();
    fs::write(vault.join("wiki/secret.md"), "SECRET-DOC-BODY\n").unwrap();
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test/fixtures/mini-app-hello");
    copy_dir(&fixture, &vault.join(APPS).join("hello"));
    let broken = vault.join(APPS).join("broken");
    fs::create_dir_all(broken.join("dist")).unwrap();
    fs::write(broken.join("manifest.json"), "{ nope").unwrap();
    let other = vault.join(APPS).join("other");
    fs::create_dir_all(other.join("dist")).unwrap();
    fs::write(other.join("dist/index.html"), "OTHER-APP-PAGE").unwrap();
    fs::write(
        other.join("manifest.json"),
        json!({"manifestVersion": 1, "id": "other", "title": "Other"}).to_string(),
    )
    .unwrap();
    vault
}

struct Harness {
    app: App<MockRuntime>,
    main: WebviewWindow<MockRuntime>,
    opened: Arc<Mutex<Vec<MiniAppWindow>>>,
    vault: PathBuf,
    _tmp: tempfile::TempDir,
}

impl Harness {
    fn new(with_vault: bool) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let vault = vault(&root);
        let picked = with_vault.then(|| vault.clone());
        let opened: Arc<Mutex<Vec<MiniAppWindow>>> = Arc::default();
        let record = Arc::clone(&opened);
        let state = AppState::new(
            SettingsStore::new(root.join("data")),
            AppInfo::current("0"),
            |_, _| {},
        )
        .with_folder_picker(move || picked.clone())
        .with_miniapp_opener(move |window| {
            record.lock().unwrap().push(window.clone());
            Ok(())
        });
        let app = mock_builder()
            .manage(state)
            .invoke_handler(app_invoke_handler::<MockRuntime>())
            .build(mock_context(noop_assets()))
            .expect("mock app");
        let main = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("main window");
        let h = Self {
            app,
            main,
            opened,
            vault,
            _tmp: tmp,
        };
        if with_vault {
            h.invoke(&h.main, "vault_open", json!({}))
                .expect("vault opens");
        }
        h
    }

    fn invoke(
        &self,
        from: &WebviewWindow<MockRuntime>,
        cmd: &str,
        args: Value,
    ) -> Result<Value, Value> {
        self.invoke_as(from, from.url().unwrap(), cmd, args)
    }

    /// origin 을 정해 부른다 — 미니앱 창이 앱 출처를 사칭하는 경우
    fn invoke_as(
        &self,
        from: &WebviewWindow<MockRuntime>,
        url: tauri::Url,
        cmd: &str,
        args: Value,
    ) -> Result<Value, Value> {
        get_ipc_response(
            from,
            InvokeRequest {
                cmd: cmd.into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url,
                body: InvokeBody::Json(args),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
        .map(|body| body.deserialize::<Value>().unwrap())
    }
}

fn get(uri: &str) -> tauri::http::Request<Vec<u8>> {
    tauri::http::Request::builder()
        .uri(uri)
        .body(Vec::new())
        .unwrap()
}

fn body(response: &tauri::http::Response<Vec<u8>>) -> String {
    String::from_utf8_lossy(response.body()).into_owned()
}

#[test]
fn the_vault_lists_its_mini_apps_and_opens_one_window_per_app() {
    let h = Harness::new(true);
    let list = h.invoke(&h.main, "miniapp_list", json!({})).unwrap();
    assert_eq!(
        list,
        json!([
            {"kind": "broken", "folder": "broken", "problem": {"kind": "not-json", "detail": list[0]["problem"]["detail"]}},
            {"kind": "ready", "id": "hello", "title": "Hello mini app", "entry": "index.html"},
            {"kind": "ready", "id": "other", "title": "Other", "entry": "index.html"}
        ])
    );
    h.invoke(&h.main, "miniapp_open", json!({"id": "hello"}))
        .unwrap();
    assert_eq!(
        h.opened.lock().unwrap().as_slice(),
        [MiniAppWindow {
            id: "hello".into(),
            title: "Hello mini app".into(),
            url: "doki-app://hello/index.html".into(),
        }]
    );
    for id in ["broken", "missing", "../hello", "miniapp-hello"] {
        let err = h
            .invoke(&h.main, "miniapp_open", json!({ "id": id }))
            .unwrap_err();
        assert_eq!(err["code"], "mini-app-missing", "{id}");
    }
    assert_eq!(
        h.opened.lock().unwrap().len(),
        1,
        "refused apps open no window"
    );

    // 보관함이 없으면 빈 목록, 열기는 no-vault
    let none = Harness::new(false);
    assert_eq!(
        none.invoke(&none.main, "miniapp_list", json!({})).unwrap(),
        json!([])
    );
    let err = none
        .invoke(&none.main, "miniapp_open", json!({"id": "hello"}))
        .unwrap_err();
    assert_eq!(err["code"], "no-vault");
}

#[test]
fn doki_app_serves_only_the_asking_windows_app_inside_its_dist() {
    let h = Harness::new(true);
    let vault = Some(h.vault.as_path());
    let hello = window_label("hello");
    let page = miniapp_response(vault, &hello, &get("doki-app://hello/index.html"));
    assert_eq!(page.status(), 200);
    assert!(body(&page).contains("Hello mini app"));
    assert!(
        page.headers()["content-security-policy"]
            .to_str()
            .unwrap()
            .contains("connect-src 'self'")
    );
    assert_eq!(
        miniapp_response(vault, &hello, &get("doki-app://hello/")).status(),
        200,
        "/ is the entry"
    );

    for (webview, uri) in [
        // 다른 앱 주소·다른 앱 창이 아닌 웹뷰
        (hello.as_str(), "doki-app://other/index.html"),
        ("main", "doki-app://hello/index.html"),
        ("web-tab-1", "doki-app://hello/index.html"),
        ("miniapp-../x", "doki-app://hello/index.html"),
        // dist 밖
        (
            hello.as_str(),
            "doki-app://hello/../../other/dist/index.html",
        ),
        (
            hello.as_str(),
            "doki-app://hello/%2e%2e/%2e%2e/other/dist/index.html",
        ),
        (
            hello.as_str(),
            "doki-app://hello/%2e%2e/%2e%2e/%2e%2e/wiki/secret.md",
        ),
        (hello.as_str(), "doki-app://hello/..%2fmanifest.json"),
    ] {
        let got = miniapp_response(vault, webview, &get(uri));
        assert_eq!(got.status(), 403, "{webview} {uri}");
        for secret in ["OTHER-APP-PAGE", "SECRET-DOC-BODY", "manifestVersion"] {
            assert!(
                !body(&got).contains(secret),
                "{webview} {uri} leaked {secret}"
            );
        }
    }
    // 고장 난 앱·없는 파일은 404, 보관함이 없으면 404
    assert_eq!(
        miniapp_response(vault, "miniapp-broken", &get("doki-app://broken/")).status(),
        404
    );
    assert_eq!(
        miniapp_response(None, &hello, &get("doki-app://hello/")).status(),
        404
    );
    // 미니앱 창은 보관함 프로토콜(vault://)로 문서를 읽지 못한다
    let doc = vault_response(
        std::slice::from_ref(&h.vault),
        &hello,
        None,
        &get("vault://localhost/wiki/secret.md"),
    );
    assert_eq!(doc.status(), 403);
    assert!(!body(&doc).contains("SECRET-DOC-BODY"));
}

#[test]
fn a_mini_app_window_cannot_call_app_commands() {
    let h = Harness::new(true);
    let mini = WebviewWindowBuilder::new(
        &h.app,
        window_label("hello"),
        tauri::WebviewUrl::CustomProtocol("doki-app://hello/index.html".parse().unwrap()),
    )
    .build()
    .expect("mini app window");
    let calls = [
        ("miniapp_list", json!({})),
        ("vault_list_tree", json!({})),
        ("wiki_read_page", json!({"rel": "wiki/secret.md"})),
        (
            "vault_write_text",
            json!({"rel": "wiki/x.md", "content": "pwned"}),
        ),
        ("diagnostics_get_state", json!({})),
    ];
    for (cmd, args) in &calls {
        // 미니앱 출처 그대로 — Tauri 권한(앱 창 capability 는 main 뿐)이나 가드가 거절한다
        let err = h.invoke(&mini, cmd, args.clone()).unwrap_err();
        assert!(err.is_string(), "{cmd}: {err}");
        // 앱 출처를 사칭해도 — 권한 검사를 지나도 미니앱 창이면 가드가 거절한다
        let err = h
            .invoke_as(
                &mini,
                doki_lib::nav::APP_ORIGIN.parse().unwrap(),
                cmd,
                args.clone(),
            )
            .unwrap_err();
        assert_eq!(err, json!("mini apps cannot call the app"), "{cmd}");
    }
    assert!(!h.vault.join("wiki/x.md").exists());
    // 같은 명령을 앱 창에서 부르면 된다
    assert!(h.invoke(&h.main, "miniapp_list", json!({})).is_ok());
}
