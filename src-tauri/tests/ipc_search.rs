//! 위키 목록·문서 목록·태그·검색 명령을 이름·인자로 불러 본다(AC-13) — 픽스처 볼트는 doki-wiki 대조표와 같은 것.
//! ui-hangul-ignore: 테스트 주석

use std::fs;
use std::path::{Path, PathBuf};

use doki_lib::{AppInfo, AppState, specta_builder};
use doki_settings::SettingsStore;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, WebviewWindow, WebviewWindowBuilder};

struct Harness {
    _app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
}

impl Harness {
    fn new(data: &Path, vault: Option<&Path>) -> Self {
        let state = AppState::new(SettingsStore::new(data), AppInfo::current("0"), |_, _| {});
        if let Some(dir) = vault {
            state.attach_vault(dir);
        }
        let app = mock_builder()
            .manage(state)
            .invoke_handler(specta_builder::<MockRuntime>().invoke_handler())
            .build(mock_context(noop_assets()))
            .expect("mock app");
        let window = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("main window");
        Self { _app: app, window }
    }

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

    fn rels(&self, query: &str, limit: Value) -> Vec<String> {
        let hits = self
            .call("search_wiki", json!({ "query": query, "limit": limit }))
            .expect("search");
        hits.as_array()
            .unwrap()
            .iter()
            .map(|h| h["rel"].as_str().unwrap().to_string())
            .collect()
    }
}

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

fn parity_vault(root: &Path) -> PathBuf {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../crates/doki-wiki/tests/fixtures/parity-vault");
    let dir = root.join("vault");
    copy_dir(&src, &dir);
    dir
}

fn parity_hits(query: &str) -> usize {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../crates/doki-wiki/tests/fixtures/search-parity.json");
    let table: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    table["searches"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["query"] == query)
        .map(|s| s["hits"].as_array().unwrap().len())
        .unwrap()
}

#[test]
fn every_wiki_command_needs_an_open_vault() {
    let tmp = tempfile::tempdir().unwrap();
    let app = Harness::new(&tmp.path().join("data"), None);
    for (cmd, args) in [
        ("wiki_list_pages", json!({})),
        ("vault_list_docs", json!({})),
        ("wiki_list_tags", json!({})),
        ("search_wiki", json!({ "query": "지식", "limit": null })),
        // 옛 판처럼 빈 질의도 보관함부터 본다
        ("search_wiki", json!({ "query": "  ", "limit": null })),
    ] {
        let err = app.call(cmd, args).expect_err(cmd);
        assert_eq!(err["code"], "no-vault", "{cmd}");
    }
}

#[test]
fn search_ranks_like_the_old_app_and_filters_by_tag() {
    let tmp = tempfile::tempdir().unwrap();
    let vault = parity_vault(tmp.path());
    let app = Harness::new(&tmp.path().join("data"), Some(&vault));
    // 한글 부분 일치 — 띄어 쓴 질의가 붙여 쓴 제목·본문 문서를 맨 위로
    let hits = app.rels("지식 관리", Value::Null);
    assert_eq!(hits[0], "wiki/지식관리.md");
    // 대조표(TS 가 쓴 기대값)와 같은 수 — 픽스처가 늘면 같이 는다
    assert_eq!(hits.len(), parity_hits("지식 관리"));
    assert_eq!(app.rels("지식 관리", json!(2)).len(), 2);
    // 0 은 기본(20)
    assert_eq!(
        app.rels("지식 관리", json!(0)).len(),
        parity_hits("지식 관리")
    );
    assert_eq!(
        app.rels("#회의", Value::Null),
        ["outputs/2026-11-보고서.md", "wiki/topics/회의록-2026.md"]
    );
    assert_eq!(
        app.rels("#회의 예산", Value::Null),
        ["wiki/topics/회의록-2026.md"]
    );
    assert!(app.rels("   ", Value::Null).is_empty());
    // 맨 위 raw/·Clippings/·templates/·숨김 폴더·루트 문서는 검색에 들지 않는다
    let all = app.rels("지식관리", json!(100));
    for rel in &all {
        assert!(
            !rel.starts_with("raw/") && !rel.starts_with("Clippings/") && rel.contains('/'),
            "{rel}"
        );
        assert!(!rel.contains("/.hidden/"), "{rel}");
    }
    let hit = &app
        .call(
            "search_wiki",
            json!({ "query": "borrow checker", "limit": null }),
        )
        .unwrap()[0];
    assert_eq!(hit["title"], "러스트 소유권");
    assert!(hit["score"].as_f64().unwrap() > 0.0);
    assert!(hit["snippet"].as_str().unwrap().contains("borrow checker"));
}

#[test]
fn lists_pages_docs_and_tags() {
    let tmp = tempfile::tempdir().unwrap();
    let vault = parity_vault(tmp.path());
    let app = Harness::new(&tmp.path().join("data"), Some(&vault));

    let pages = app.call("wiki_list_pages", json!({})).unwrap();
    let pages = pages.as_array().unwrap();
    let by_rel = |rel: &str| pages.iter().find(|p| p["rel"] == rel).unwrap().clone();
    assert_eq!(
        by_rel("wiki/not-map.md")["frontmatterError"],
        json!({ "kind": "not-map" })
    );
    assert_eq!(
        by_rel("wiki/broken-yaml.md")["frontmatterError"]["kind"],
        "invalid"
    );
    assert!(
        by_rel("wiki/INDEX.md").get("body").is_none(),
        "list carries no body"
    );
    let index_links = by_rel("wiki/INDEX.md")["links"].clone();
    let readme = index_links
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["target"] == "projects/doki/README")
        .unwrap()
        .clone();
    assert_eq!(readme["vaultFile"], true);
    assert!(by_rel("wiki/지식관리.md")["size"].as_f64().unwrap() > 0.0);

    let docs = app.call("vault_list_docs", json!({})).unwrap();
    let docs = docs.as_array().unwrap();
    assert!(
        docs.iter().all(|d| d.as_object().unwrap().len() == 2),
        "rel and title only"
    );
    assert!(docs.iter().any(|d| d["rel"] == "projects/doki/raw/초안.md"));
    assert!(
        !docs
            .iter()
            .any(|d| d["rel"] == "README.md" || d["rel"] == "raw/원본.md")
    );

    let tags = app.call("wiki_list_tags", json!({})).unwrap();
    assert_eq!(
        tags[0],
        json!({ "tag": "rust", "count": 2, "rels": ["projects/doki/README.md", "wiki/topics/rust/러스트-소유권.md"] })
    );
}

#[test]
fn a_changed_document_is_read_again() {
    let tmp = tempfile::tempdir().unwrap();
    let vault = parity_vault(tmp.path());
    let app = Harness::new(&tmp.path().join("data"), Some(&vault));
    assert!(app.rels("새로운낱말", Value::Null).is_empty());
    let diary = vault.join("private/일기.md");
    let mut text = fs::read_to_string(&diary).unwrap();
    text.push_str("새로운낱말 을 적었다.\n");
    fs::write(&diary, text).unwrap();
    assert_eq!(app.rels("새로운낱말", Value::Null), ["private/일기.md"]);
}

#[cfg(unix)]
#[test]
fn an_unreadable_doc_root_is_a_docs_failure_with_detail() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let vault = parity_vault(tmp.path());
    let app = Harness::new(&tmp.path().join("data"), Some(&vault));
    let areas = vault.join("areas");
    fs::set_permissions(&areas, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read_dir(&areas).is_ok() {
        // root 로 돌면 권한을 지워도 읽힌다 — 이 사례는 확인할 수 없다
        fs::set_permissions(&areas, fs::Permissions::from_mode(0o755)).unwrap();
        eprintln!("skipped: running as a user that ignores permissions");
        return;
    }
    let docs = app.call("vault_list_docs", json!({}));
    let search = app.call("search_wiki", json!({ "query": "지식", "limit": null }));
    let tags = app.call("wiki_list_tags", json!({}));
    fs::set_permissions(&areas, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(docs.unwrap_err()["code"], "docs-failed");
    let search = search.unwrap_err();
    assert_eq!(search["code"], "search-failed");
    assert!(!search["detail"].as_str().unwrap().is_empty());
    assert_eq!(tags.unwrap_err()["code"], "tags-failed");
}
