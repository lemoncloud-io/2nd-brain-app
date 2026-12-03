//! 바깥 열기 명령(openExternal·openInBrowser·revealInFinder·openInObsidian)·창 닫기를 이름·인자로 불러 본다(AC-48).
//! 실제 OS 열기는 주입한 훅이 기록으로 대신한다. ui-hangul-ignore: 테스트 주석

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use doki_git::{Git, GitRuntime, host_target};
use doki_lib::commands::open::CloseAction;
use doki_lib::opener::OpenRequest;
use doki_lib::{AppInfo, AppState, specta_builder};
use doki_settings::SettingsStore;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Manager, WebviewWindow, WebviewWindowBuilder};

type Log = Arc<Mutex<Vec<OpenRequest>>>;

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources/git")
        .join(host_target());
    let empty = std::env::temp_dir().join("doki-ipc-open-empty.gitconfig");
    fs::write(&empty, "").unwrap();
    let mut base: BTreeMap<String, String> = std::env::vars().collect();
    base.retain(|k, _| !k.starts_with("GIT_"));
    base.insert(
        "GIT_CONFIG_GLOBAL".into(),
        empty.to_string_lossy().into_owned(),
    );
    base.insert(
        "GIT_CONFIG_SYSTEM".into(),
        empty.to_string_lossy().into_owned(),
    );
    Git::new(
        GitRuntime::from_root(root).expect("run node scripts/fetch-git.mjs"),
        base.into_iter().collect(),
    )
    .unwrap()
}

struct Harness {
    _app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    log: Log,
    closed: Arc<Mutex<Vec<CloseAction>>>,
}

/// `fail_url` 이면 주소 열기만 Err — 설치 안 된 앱의 주소(obsidian://)를 흉내 낸다
fn harness(data: &Path, pick: PathBuf, fail_url: bool) -> Harness {
    let log: Log = Arc::default();
    let seen = log.clone();
    let closed: Arc<Mutex<Vec<CloseAction>>> = Arc::default();
    let closes = closed.clone();
    let state = AppState::new(SettingsStore::new(data), AppInfo::current("0"), |_, _| {})
        .with_git(Some(git()))
        .with_folder_picker(move || Some(pick.clone()))
        .with_window_closer(move |action| closes.lock().unwrap().push(action))
        .with_opener(move |req| {
            let refuse = fail_url && matches!(req, OpenRequest::Url(_));
            seen.lock().unwrap().push(req);
            if refuse {
                Err("no handler".into())
            } else {
                Ok(())
            }
        });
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
        log,
        closed,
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

    fn taken(&self) -> Vec<OpenRequest> {
        std::mem::take(&mut *self.log.lock().unwrap())
    }
}

struct Opened {
    h: Harness,
    _v: tempfile::TempDir,
    dir: PathBuf,
    _data: tempfile::TempDir,
}

/// 뼈대 full 보관함 — 폴더 이름 앞에 `prefix`(공백·한글 시험용)
fn opened_named(fail_url: bool, prefix: &str) -> Opened {
    let v = tempfile::Builder::new().prefix(prefix).tempdir().unwrap();
    let d = v.path();
    for dir in ["wiki", "raw", "Clippings", "templates"] {
        fs::create_dir_all(d.join(dir)).unwrap();
        fs::write(d.join(dir).join(".gitkeep"), "").unwrap();
    }
    fs::write(d.join("VAULT_RULES.md"), "# rules\n").unwrap();
    fs::write(d.join("wiki/INDEX.md"), "# 목차\n").unwrap();
    let data = tempfile::tempdir().unwrap();
    let h = harness(data.path(), d.to_path_buf(), fail_url);
    let status = h.call("vault_open", json!({})).unwrap();
    assert_eq!(status["valid"], true, "{status}");
    let dir = PathBuf::from(status["vaultDir"].as_str().unwrap());
    Opened {
        h,
        _v: v,
        dir,
        _data: data,
    }
}

fn opened() -> Opened {
    opened_named(false, "v")
}

#[test]
fn only_http_https_and_mailto_reach_the_os() {
    let data = tempfile::tempdir().unwrap();
    let h = harness(data.path(), data.path().to_path_buf(), false);
    for ok in [
        "https://example.com/a?b=1",
        "http://example.com",
        "mailto:a@example.com",
    ] {
        h.call("open_external", json!({ "url": ok })).unwrap();
        assert_eq!(h.taken(), vec![OpenRequest::Url(ok.into())], "{ok}");
    }
    for bad in [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "obsidian://open?path=/x",
        "data:text/html,<p>",
        "",
        "not a url",
        "://nope",
    ] {
        h.call("open_external", json!({ "url": bad })).unwrap();
        assert_eq!(h.taken(), vec![], "{bad:?}");
    }
}

#[test]
fn open_in_browser_opens_html_and_office_inside_the_vault_only() {
    let o = opened();
    fs::write(o.dir.join("wiki/a.html"), "<p>").unwrap();
    fs::write(o.dir.join("wiki/b.docx"), "x").unwrap();
    for rel in ["wiki/a.html", "wiki/b.docx"] {
        o.h.call("open_in_browser", json!({ "rel": rel })).unwrap();
        assert_eq!(o.h.taken(), vec![OpenRequest::Path(o.dir.join(rel))]);
    }
    for rel in ["wiki/INDEX.md", "../a.html", "/etc/hosts", "wiki/none.html"] {
        o.h.call("open_in_browser", json!({ "rel": rel })).unwrap();
        assert_eq!(o.h.taken(), vec![], "{rel}");
    }
}

#[cfg(unix)]
#[test]
fn a_html_link_to_a_file_outside_or_of_another_kind_is_refused() {
    let o = opened();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("x.sh"), "echo").unwrap();
    std::os::unix::fs::symlink(outside.path().join("x.sh"), o.dir.join("wiki/a.html")).unwrap();
    fs::write(o.dir.join("wiki/run.command"), "echo").unwrap();
    std::os::unix::fs::symlink(o.dir.join("wiki/run.command"), o.dir.join("wiki/b.html")).unwrap();
    for rel in ["wiki/a.html", "wiki/b.html"] {
        o.h.call("open_in_browser", json!({ "rel": rel })).unwrap();
        assert_eq!(o.h.taken(), vec![], "{rel}");
    }
}

#[test]
fn nothing_opens_without_a_vault() {
    let data = tempfile::tempdir().unwrap();
    let h = harness(data.path(), data.path().to_path_buf(), false);
    h.call("open_in_browser", json!({ "rel": "a.html" }))
        .unwrap();
    h.call("reveal_in_finder", json!({ "rel": "a.md" }))
        .unwrap();
    assert_eq!(h.taken(), vec![]);
}

#[test]
fn reveal_shows_inside_paths_and_refuses_outside_ones() {
    let o = opened();
    o.h.call("reveal_in_finder", json!({ "rel": "wiki/INDEX.md" }))
        .unwrap();
    assert_eq!(
        o.h.taken(),
        vec![OpenRequest::Reveal(o.dir.join("wiki/INDEX.md"))]
    );
    for rel in ["../x", "/etc/hosts", ".git/config"] {
        o.h.call("reveal_in_finder", json!({ "rel": rel })).unwrap();
        assert_eq!(o.h.taken(), vec![], "{rel}");
    }
}

#[test]
fn obsidian_needs_a_vault_and_a_path_inside_it() {
    let data = tempfile::tempdir().unwrap();
    let none = harness(data.path(), data.path().to_path_buf(), false);
    let err = none
        .call("open_in_obsidian", json!({ "rel": null }))
        .unwrap_err();
    assert_eq!(err["kind"], "no-vault");
    assert_eq!(none.taken(), vec![]);

    let o = opened();
    let err =
        o.h.call("open_in_obsidian", json!({ "rel": "../x" }))
            .unwrap_err();
    assert_eq!(err["kind"], "outside-vault");
    assert_eq!(o.h.taken(), vec![]);
}

#[test]
fn obsidian_opens_the_vault_or_a_page_with_a_percent_encoded_path() {
    let o = opened_named(false, "내 보관함 ");
    let ok =
        o.h.call("open_in_obsidian", json!({ "rel": null }))
            .unwrap();
    assert_eq!(ok["via"], "obsidian");
    let taken = o.h.taken();
    let [OpenRequest::Url(url)] = taken.as_slice() else {
        panic!("one url request, got {taken:?}");
    };
    // 절대 경로의 머리 — POSIX 는 `/`, Windows 는 드라이브(`C:\`)
    let head = if cfg!(windows) { "%3A%5C" } else { "path=%2F" };
    assert!(url.starts_with("obsidian://open?path="), "{url}");
    assert!(url.contains(head), "{url}");
    assert!(
        url.contains("%EB%82%B4%20%EB%B3%B4%EA%B4%80%ED%95%A8%20"),
        "{url}"
    );
    assert!(!url.contains(' ') && !url.contains('내'), "{url}");

    o.h.call("open_in_obsidian", json!({ "rel": "wiki/INDEX.md" }))
        .unwrap();
    let taken = o.h.taken();
    let [OpenRequest::Url(url)] = taken.as_slice() else {
        panic!("one url request, got {taken:?}");
    };
    let sep = if cfg!(windows) { "%5C" } else { "%2F" };
    assert!(url.ends_with(&format!("{sep}wiki{sep}INDEX.md")), "{url}");
}

#[test]
fn obsidian_falls_back_to_the_folder_when_the_url_has_no_handler() {
    let o = opened_named(true, "v");
    let ok =
        o.h.call("open_in_obsidian", json!({ "rel": "wiki/INDEX.md" }))
            .unwrap();
    assert_eq!(ok["via"], "folder");
    let taken = o.h.taken();
    assert_eq!(taken.len(), 2, "{taken:?}");
    assert!(matches!(taken[0], OpenRequest::Url(_)), "{taken:?}");
    assert_eq!(taken[1], OpenRequest::Path(o.dir.join("wiki/INDEX.md")));
}

#[test]
fn close_window_closes_the_window_or_ends_a_quitting_app() {
    let o = opened();
    o.h.call("close_window", json!({})).unwrap();
    o.h._app.state::<AppState>().quit_started();
    o.h.call("close_window", json!({})).unwrap();
    assert_eq!(
        *o.h.closed.lock().unwrap(),
        vec![CloseAction::Close, CloseAction::Quit]
    );
}
