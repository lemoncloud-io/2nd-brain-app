//! 보관함 명령을 이름·인자로 불러 본다 — 열기·최근·트리·읽기·저장(`edit:` 커밋)·잠금·변경 알림(AC-11).
//! 폴더 고르기 창은 정해 둔 폴더로, git 은 번들 git 으로. ui-hangul-ignore: 테스트 주석

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use doki_git::{Git, GitRuntime, host_target};
use doki_lib::{AppInfo, AppState, events, specta_builder};
use doki_settings::SettingsStore;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, WebviewWindow, WebviewWindowBuilder};

type Seen = Arc<Mutex<Vec<(String, Value)>>>;

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources/git")
        .join(host_target());
    let empty = std::env::temp_dir().join("doki-ipc-vault-empty.gitconfig");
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
    events: Seen,
}

fn harness(data: &Path, pick: Option<PathBuf>) -> Harness {
    let events: Seen = Arc::default();
    let seen = events.clone();
    let state = AppState::new(
        SettingsStore::new(data),
        AppInfo::current("0"),
        move |event, payload| seen.lock().unwrap().push((event.to_string(), payload)),
    )
    .with_git(Some(git()))
    .with_folder_picker(move || pick.clone());
    doki_lib::commands::vault::resume(&state);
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

    fn changed(&self) -> Vec<Value> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| e == events::WIKI_CHANGED)
            .map(|(_, p)| p.clone())
            .collect()
    }
}

/// 뼈대 full 보관함 + 첫 커밋
fn vault(git: &Git) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    for dir in ["wiki", "raw", "Clippings", "templates"] {
        fs::create_dir_all(d.join(dir)).unwrap();
        fs::write(d.join(dir).join(".gitkeep"), "").unwrap();
    }
    fs::write(d.join("VAULT_RULES.md"), "# rules\n").unwrap();
    fs::write(d.join("wiki/INDEX.md"), "# 목차\n").unwrap();
    git.run(d, &["init", "-q", "-b", "main"]).unwrap();
    git.run(d, &["add", "-A"]).unwrap();
    git.run(
        d,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "chore: create vault",
        ],
    )
    .unwrap();
    tmp
}

#[test]
fn without_a_vault_status_is_empty_and_vault_commands_say_no_vault() {
    let data = tempfile::tempdir().unwrap();
    let h = harness(data.path(), None);
    let status = h.call("vault_get_status", json!({})).unwrap();
    assert_eq!(status["vaultDir"], Value::Null);
    assert_eq!(status["valid"], false);
    assert_eq!(status["recentVaults"], json!([]));
    assert_eq!(
        h.call("vault_list_tree", json!({})).unwrap_err()["code"],
        "no-vault"
    );
    assert_eq!(
        h.call("wiki_read_page", json!({ "rel": "wiki/INDEX.md" }))
            .unwrap_err()["code"],
        "no-vault"
    );
    // 고르기 창을 닫았다 — 그대로
    assert_eq!(
        h.call("vault_open", json!({})).unwrap()["vaultDir"],
        Value::Null
    );
}

#[test]
fn opening_reading_and_saving_a_vault_leaves_an_edit_commit() {
    let git = git();
    let v = vault(&git);
    let data = tempfile::tempdir().unwrap();
    let h = harness(data.path(), Some(v.path().to_path_buf()));

    let status = h.call("vault_open", json!({})).unwrap();
    assert_eq!(status["valid"], true, "{status}");
    assert_eq!(status["kind"], "full");
    let opened = status["vaultDir"].as_str().unwrap().to_string();
    assert_eq!(status["recentVaults"], json!([opened.clone()]));
    assert!(h.changed().contains(&json!([])), "tabs are told to reread");

    let tree = h.call("vault_list_tree", json!({})).unwrap();
    let rels: Vec<&str> = tree
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["rel"].as_str().unwrap())
        .collect();
    assert!(rels.contains(&"wiki/INDEX.md"), "{rels:?}");
    let entry = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["rel"] == "wiki/INDEX.md")
        .unwrap();
    assert_eq!(
        (entry["kind"].clone(), entry["ext"].clone()),
        (json!("file"), json!(".md"))
    );
    assert!(entry["mtimeMs"].as_f64().unwrap() > 0.0);

    let page = h
        .call("wiki_read_page", json!({ "rel": "wiki/INDEX.md" }))
        .unwrap();
    assert_eq!(page["text"], "# 목차\n");
    let hash = page["hash"].as_str().unwrap().to_string();

    let saved = h
        .call(
            "wiki_write_page",
            json!({ "rel": "wiki/INDEX.md", "text": "# 목차\n\n- 새 항목\n", "baseHash": hash }),
        )
        .unwrap();
    let new_hash = saved["hash"].as_str().unwrap().to_string();
    assert_ne!(new_hash, hash);
    let log = git.run(v.path(), &["log", "--format=%s"]).unwrap();
    assert_eq!(log.lines().next(), Some("edit: INDEX"));
    assert_eq!(log.lines().count(), 2);

    // 낡은 hash — 거절, 파일 그대로
    let stale = h
        .call(
            "wiki_write_page",
            json!({ "rel": "wiki/INDEX.md", "text": "덮어쓰기", "baseHash": hash }),
        )
        .unwrap_err();
    assert_eq!(stale["code"], "file-changed");
    assert_eq!(
        fs::read_to_string(v.path().join("wiki/INDEX.md")).unwrap(),
        "# 목차\n\n- 새 항목\n"
    );

    // 볼트 밖·md 아님·숨김 폴더
    let bad = |rel: &str| {
        h.call(
            "wiki_write_page",
            json!({ "rel": rel, "text": "x", "baseHash": new_hash }),
        )
        .unwrap_err()["code"]
            .clone()
    };
    assert_eq!(bad("../escape.md"), "bad-path");
    assert_eq!(bad(".git/config"), "bad-path");
    assert_eq!(bad("VAULT_RULES.txt"), "md-only");
    assert_eq!(
        h.call("wiki_read_page", json!({ "rel": "../x.md" }))
            .unwrap_err()["code"],
        "page-unreadable"
    );
    assert_eq!(
        h.call("wiki_get_edit_lock", json!({})).unwrap(),
        Value::Null
    );

    // 앱을 다시 켜면 마지막 보관함이 그대로
    drop(h);
    let again = harness(data.path(), None);
    let status = again.call("vault_get_status", json!({})).unwrap();
    assert_eq!(status["vaultDir"], opened.as_str());
    assert_eq!(status["valid"], true);
}

#[test]
fn a_human_edit_on_disk_is_pushed_as_a_change() {
    let git = git();
    let v = vault(&git);
    let data = tempfile::tempdir().unwrap();
    let h = harness(data.path(), Some(v.path().to_path_buf()));
    h.call("vault_open", json!({})).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    fs::write(v.path().join("wiki/새 문서.md"), "# 새\n").unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until
        && !h
            .changed()
            .iter()
            .any(|p| p.as_array().is_some_and(|a| !a.is_empty()))
    {
        std::thread::sleep(Duration::from_millis(50));
    }
    let batches = h.changed();
    assert!(
        batches
            .iter()
            .any(|p| p.as_array().unwrap().contains(&json!("wiki/새 문서.md"))),
        "{batches:?}"
    );
}

#[test]
fn recent_vaults_only_open_folders_already_in_the_list() {
    let git = git();
    let a = vault(&git);
    let data = tempfile::tempdir().unwrap();
    let h = harness(data.path(), Some(a.path().to_path_buf()));
    h.call("vault_open", json!({})).unwrap();
    let other = tempfile::tempdir().unwrap();
    let refused = h
        .call("vault_open_recent", json!({ "dir": other.path() }))
        .unwrap();
    assert_eq!(refused["error"], json!({ "code": "not-recent" }));
    assert_eq!(
        h.call("vault_open_recent", json!({ "dir": "" })).unwrap()["error"],
        json!({ "code": "no-vault-dir" })
    );
    // 대소문자·꼬리 구분자가 달라도 같은 목록 항목 — 열리는 것은 목록에 적힌 그 폴더
    // (mac·Windows 파일 시스템은 대소문자를 가리지 않아 대문자 입력도 열린다 — 그래도 목록 표기로 연다)
    let listed = format!("{}/", a.path().to_string_lossy().to_uppercase());
    let ok = h
        .call("vault_open_recent", json!({ "dir": listed }))
        .unwrap();
    assert_eq!(ok["valid"], true, "{ok}");
    assert_eq!(ok["error"], Value::Null);
    assert_eq!(ok["vaultDir"], json!(a.path().to_string_lossy()), "{ok}");
    assert_eq!(
        ok["recentVaults"],
        json!([a.path().to_string_lossy()]),
        "{ok}"
    );
}

#[test]
fn a_vault_deleted_and_recreated_is_watched_again_when_reopened() {
    let git = git();
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("v");
    let seed = vault(&git);
    let copy = |to: &Path| {
        fs::create_dir_all(to).unwrap();
        for entry in ["wiki", "raw", "Clippings", "templates"] {
            fs::create_dir_all(to.join(entry)).unwrap();
        }
        fs::copy(
            seed.path().join("VAULT_RULES.md"),
            to.join("VAULT_RULES.md"),
        )
        .unwrap();
    };
    copy(&dir);
    let data = tempfile::tempdir().unwrap();
    let h = harness(data.path(), Some(dir.clone()));
    h.call("vault_open", json!({})).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    // 열기 자체도 빈 묶음을 보낸다 — 그 뒤에 오는 것만 센다
    let opened = h.changed().len();
    fs::remove_dir_all(&dir).unwrap();
    // 지워짐은 빈 묶음 하나로 오고, 그때 감시는 끝난다
    let until = Instant::now() + Duration::from_secs(8);
    while Instant::now() < until && h.changed().len() == opened {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(h.changed()[opened..], [json!([])], "deletion is reported");
    copy(&dir);
    h.call("vault_open", json!({})).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    fs::write(dir.join("wiki/다시.md"), "# 다시\n").unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    let seen = || {
        h.changed()
            .iter()
            .any(|p| p.as_array().unwrap().contains(&json!("wiki/다시.md")))
    };
    while Instant::now() < until && !seen() {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(seen(), "{:?}", h.changed());
}

fn vault_get(
    vaults: &[PathBuf],
    webview: &str,
    origin: Option<&str>,
    path: &str,
) -> tauri::http::Response<Vec<u8>> {
    let mut request = tauri::http::Request::builder().uri(format!("vault://localhost{path}"));
    if let Some(origin) = origin {
        request = request.header("Origin", origin);
    }
    let dev: tauri::Url = "http://localhost:5174".parse().unwrap();
    doki_lib::vault_response(
        vaults,
        webview,
        Some(&dev),
        &request.body(Vec::new()).unwrap(),
    )
}

#[test]
fn only_the_app_window_reads_the_vault_and_cors_opens_to_app_origins_only() {
    let git = git();
    let v = vault(&git);
    let vaults = vec![v.path().to_path_buf()];
    let acao = |res: &tauri::http::Response<Vec<u8>>| {
        res.headers()
            .get("access-control-allow-origin")
            .map(|h| h.to_str().unwrap().to_string())
    };
    // 앱 창, 앱 출처 — 읽히고 그 출처로만 열린다
    let ok = vault_get(&vaults, "main", Some("tauri://localhost"), "/wiki/INDEX.md");
    assert_eq!(ok.status(), 200);
    assert_eq!(ok.body(), "# 목차\n".as_bytes());
    assert_eq!(acao(&ok).as_deref(), Some("tauri://localhost"));
    assert_eq!(ok.headers().get("vary").unwrap(), "Origin");
    // 오류도 앱 출처면 상태를 읽을 수 있다
    let missing = vault_get(&vaults, "main", Some("http://tauri.localhost"), "/none.md");
    assert_eq!(
        (missing.status().as_u16(), acao(&missing).as_deref()),
        (404, Some("http://tauri.localhost"))
    );
    // 웹 페이지 출처·갇힌 iframe(null)·출처 없음 — 응답은 가도 CORS 는 닫힌다
    for origin in [Some("https://evil.example"), Some("null"), None] {
        let res = vault_get(&vaults, "main", origin, "/wiki/INDEX.md");
        assert_eq!(acao(&res), None, "{origin:?}");
    }
    // 웹 탭(자식 웹뷰)은 보관함을 못 본다 — 앱 출처를 사칭해도
    for webview in ["web-1", "web", ""] {
        let res = vault_get(
            &vaults,
            webview,
            Some("tauri://localhost"),
            "/wiki/INDEX.md",
        );
        assert_eq!(res.status(), 403, "{webview}");
        assert!(!res.body().starts_with(b"# "), "{webview}");
    }
}

#[test]
fn picking_a_file_instead_of_a_folder_reports_what_is_missing() {
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("not-a-folder.txt");
    fs::write(&file, "x").unwrap();
    let h = harness(data.path(), Some(file.clone()));
    let status = h.call("vault_open", json!({})).unwrap();
    assert_eq!(status["error"]["code"], "not-vault");
    assert_eq!(status["error"]["dir"], file.to_string_lossy().as_ref());
    assert!(
        status["error"]["missing"]
            .as_array()
            .unwrap()
            .contains(&json!("wiki"))
    );
    assert_eq!(status["vaultDir"], Value::Null, "settings untouched");
}

#[test]
fn saving_without_the_bundled_git_fails_with_git_missing() {
    let git = git();
    let v = vault(&git);
    let data = tempfile::tempdir().unwrap();
    let state = AppState::new(
        SettingsStore::new(data.path()),
        AppInfo::current("0"),
        |_, _| {},
    )
    .with_folder_picker({
        let dir = v.path().to_path_buf();
        move || Some(dir.clone())
    });
    let app = mock_builder()
        .manage(state)
        .invoke_handler(specta_builder::<MockRuntime>().invoke_handler())
        .build(mock_context(noop_assets()))
        .unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let h = Harness {
        _app: app,
        window,
        events: Arc::default(),
    };
    h.call("vault_open", json!({})).unwrap();
    let page = h
        .call("wiki_read_page", json!({ "rel": "wiki/INDEX.md" }))
        .unwrap();
    let err = h
        .call(
            "wiki_write_page",
            json!({ "rel": "wiki/INDEX.md", "text": "x", "baseHash": page["hash"] }),
        )
        .unwrap_err();
    assert_eq!(err["code"], "git-missing");
}
