//! 자료 넣기 명령을 이름·인자로 불러 본다(AC-23) — 뼈대 보관함에서 문서·주소가 `Clippings/` 의 글이 되고,
//! 보관함 없음·읽기 중심 폴더·위키화 중·빈 경로·드롭 뒤 지운 파일은 종류로 거절하는지.
//! ui-hangul-ignore: 테스트 — 기대하는 글
#![cfg(unix)]

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};

use doki_git::{Git, GitRuntime, host_target};
use doki_lib::{AppInfo, AppState, specta_builder};
use doki_settings::SettingsStore;
use doki_vault::EditLock;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Manager, WebviewWindow, WebviewWindowBuilder};

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources/git")
        .join(host_target());
    let empty = std::env::temp_dir().join("doki-ipc-clip-empty.gitconfig");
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

struct Harness {
    app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
}

impl Harness {
    fn new(data: &Path, vault: Option<PathBuf>) -> Self {
        Self::with_files(data, vault, || None)
    }

    fn with_files(
        data: &Path,
        vault: Option<PathBuf>,
        pick: impl Fn() -> Option<Vec<PathBuf>> + Send + Sync + 'static,
    ) -> Self {
        let state = AppState::new(SettingsStore::new(data), AppInfo::current("0"), |_, _| {})
            .with_folder_picker(move || vault.clone())
            .with_file_picker(pick);
        let app = mock_builder()
            .manage(state)
            .invoke_handler(specta_builder::<MockRuntime>().invoke_handler())
            .build(mock_context(noop_assets()))
            .expect("mock app");
        let window = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("main window");
        let h = Self { app, window };
        h.call("vault_open", json!({}));
        h
    }

    fn call(&self, cmd: &str, args: Value) -> Value {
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
        .unwrap_or_else(|err| panic!("{cmd} rejected: {err:?}"))
    }
}

fn dirs() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let (data, vault) = (root.join("data"), root.join("vault"));
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(&vault).unwrap();
    (tmp, data, vault)
}

fn full_vault(vault: &Path) {
    let skeleton = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../resources/vault-kit/projects/doki-app/vault-skeleton");
    doki_vault::create_vault(&git(), vault, &skeleton, None).expect("create vault");
}

/// 한 번 묻는 글 서버
fn page_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 && line != "\r\n" {
                line.clear();
            }
            let body = "회의 메모\n둘째 줄\n";
            let mut stream = stream;
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: text/plain; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    base
}

fn added(outcome: &Value) -> String {
    assert_eq!(outcome["status"], "added", "{outcome}");
    let path = outcome["path"].as_str().unwrap().to_string();
    fs::read_to_string(&path).unwrap()
}

#[test]
fn documents_and_pages_become_clippings_in_a_full_vault() {
    let (_tmp, data, vault) = dirs();
    full_vault(&vault);
    let h = Harness::new(&data, Some(vault.clone()));
    let docx =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test/fixtures/corpus/report.docx");
    let outcome = h.call("clip_file", json!({ "path": docx }));
    let text = added(&outcome);
    let path = PathBuf::from(outcome["path"].as_str().unwrap());
    assert_eq!(path.parent().unwrap(), vault.join("Clippings"));
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    assert!(
        name.ends_with("-report.md") && name.len() == "2026-11-30-report.md".len(),
        "{name}"
    );
    assert!(
        text.starts_with("---\ntitle: report\nsource: report.docx\nclipped: "),
        "{text}"
    );

    let base = page_server();
    let page = h.call("clip_url", json!({ "url": format!("{base}/memo") }));
    let text = added(&page);
    assert!(text.contains(&format!("source: {base}/memo\n")), "{text}");
    assert!(text.ends_with("\n---\n\n회의 메모\n둘째 줄\n"), "{text}");

    assert_eq!(
        h.call("clip_file", json!({ "path": "" })),
        json!({ "status": "refused", "reason": { "kind": "no-file-path" } })
    );
    assert_eq!(
        h.call("clip_file", json!({ "path": vault.join("gone.pdf") })),
        json!({ "status": "refused", "reason": { "kind": "gone-after-drop" } })
    );
    assert_eq!(
        h.call("clip_url", json!({ "url": "file:///etc/passwd" })),
        json!({ "status": "refused", "reason": { "kind": "not-web-address" } })
    );
}

fn vault_get(vaults: &[PathBuf], webview: &str, path: &str) -> tauri::http::Response<Vec<u8>> {
    let request = tauri::http::Request::builder()
        .uri(format!("vault://localhost{path}"))
        .body(Vec::new())
        .unwrap();
    doki_lib::vault_response(vaults, webview, None, &request)
}

#[test]
fn office_documents_preview_as_locked_html_only_for_the_app_window() {
    let (_tmp, _data, vault) = dirs();
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test/fixtures/corpus");
    fs::copy(corpus.join("report.docx"), vault.join("report.docx")).unwrap();
    fs::write(vault.join("broken.pptx"), "not a zip").unwrap();
    let vaults = vec![vault.clone()];

    let ok = vault_get(&vaults, "main", "/report.docx?preview");
    assert_eq!(ok.status(), 200);
    assert_eq!(
        ok.headers().get("content-security-policy").unwrap(),
        doki_clip::preview::OFFICE_PREVIEW_CSP
    );
    let html = String::from_utf8(ok.body().clone()).unwrap();
    assert!(html.starts_with("<!doctype html>"), "{html}");
    assert!(!html.contains("<script"), "{html}");
    // 미리보기 없이 물으면 원본도 내주지 않는다 — 변환은 `?preview` 일 때만
    assert_eq!(vault_get(&vaults, "main", "/report.docx").status(), 403);

    assert_eq!(
        vault_get(&vaults, "main", "/broken.pptx?preview").status(),
        422
    );
    assert_eq!(
        vault_get(&vaults, "main", "/gone.docx?preview").status(),
        404
    );
    assert_eq!(
        vault_get(&vaults, "web-1", "/report.docx?preview").status(),
        403
    );
}

#[test]
fn clipping_waits_while_the_vault_is_being_wikified() {
    let (_tmp, data, vault) = dirs();
    full_vault(&vault);
    let h = Harness::new(&data, Some(vault.clone()));
    let state = h.app.state::<AppState>();
    let guard = state.begin_activity(&vault, EditLock::Ingest).unwrap();
    assert_eq!(
        h.call("clip_url", json!({ "url": "https://example.com/" })),
        json!({ "status": "refused", "reason": { "kind": "busy", "activity": "ingest" } })
    );
    drop(guard);
}

#[test]
fn a_folder_without_the_skeleton_or_no_vault_has_no_inbox() {
    let (_tmp, data, vault) = dirs();
    fs::create_dir_all(vault.join("wiki")).unwrap();
    fs::write(vault.join("wiki/a.md"), "# A\n").unwrap();
    let h = Harness::new(&data, Some(vault.clone()));
    assert_eq!(
        h.call("clip_url", json!({ "url": "https://example.com/" })),
        json!({ "status": "refused", "reason": { "kind": "read-only-folder" } })
    );
    assert!(!vault.join("Clippings").exists());

    let (_tmp2, data2, _) = dirs();
    let none = Harness::new(&data2, None);
    assert_eq!(
        none.call("clip_file", json!({ "path": "/tmp/x.md" })),
        json!({ "status": "refused", "reason": { "kind": "no-vault" } })
    );
}

/// 고르기 창이 돌려준 경로를 모두 그대로 주고, 닫으면(취소) 오류가 아니라 빈 목록
#[test]
fn pick_files_returns_every_chosen_path_and_cancel_is_empty() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let (_tmp, data, vault) = dirs();
    full_vault(&vault);
    let (a, b) = (vault.join("../회의 메모.md"), vault.join("../report.docx"));
    let chosen = vec![a.clone(), b.clone()];
    let first = AtomicBool::new(true);
    let h = Harness::with_files(&data, Some(vault), move || {
        first.swap(false, Ordering::SeqCst).then(|| chosen.clone())
    });
    assert_eq!(h.call("clip_pick_files", json!({})), json!([a, b]));
    assert_eq!(h.call("clip_pick_files", json!({})), json!([]));
}
