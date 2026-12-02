//! 그래프 입력·링크 없는 언급·점검 명령을 이름·인자로 불러 본다(AC-15). 점검의 병합 전 검증은 번들 git 으로 돈다.
//! ui-hangul-ignore: 테스트 주석·볼트 데이터

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use doki_git::{Git, GitRuntime, host_target};
use doki_lib::{AppInfo, AppState, specta_builder};
use doki_settings::SettingsStore;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, WebviewWindow, WebviewWindowBuilder};

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources/git")
        .join(host_target());
    let empty = std::env::temp_dir().join("doki-ipc-graph-empty.gitconfig");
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
    _app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
}

impl Harness {
    fn new(data: &Path, vault: Option<&Path>, with_git: bool) -> Self {
        let state = AppState::new(SettingsStore::new(data), AppInfo::current("0"), |_, _| {})
            .with_git(with_git.then(git));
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
}

fn write(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// 뼈대로 만든 보관함 + 링크·끊긴 링크·같은 키 두 번·언급이 든 문서
fn vault(root: &Path) -> PathBuf {
    let dir = root.join("vault");
    fs::create_dir_all(&dir).unwrap();
    let skeleton = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../resources/vault-kit/projects/doki-app/vault-skeleton");
    doki_vault::create_vault(&git(), &dir, &skeleton, None).expect("create vault");
    write(
        &dir,
        "wiki/a.md",
        "---\ntitle: 가나다\n---\n# 가나다\n\n[[b]] [[없음]]\n",
    );
    write(
        &dir,
        "wiki/b.md",
        "---\ntitle: b\ntitle: c\n---\n# b\n\n가나다 를 적는다.\n",
    );
    write(&dir, "courses/c.md", "# c\n\n[[a]] [[유령]]\n");
    write(&dir, "raw/r.md", "# r\n\n[[a]]\n");
    let git = git();
    git.run(&dir, &["add", "-A"]).unwrap();
    git.run(
        &dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-q",
            "-m",
            "pages",
        ],
    )
    .unwrap();
    dir
}

#[test]
fn every_command_needs_an_open_vault() {
    let tmp = tempfile::tempdir().unwrap();
    let app = Harness::new(&tmp.path().join("data"), None, true);
    for (cmd, args) in [
        ("wiki_list_graph_pages", json!({})),
        ("wiki_unlinked_mentions", json!({ "rel": "wiki/a.md" })),
        ("wiki_lint", json!({})),
    ] {
        assert_eq!(
            app.call(cmd, args).expect_err(cmd)["code"],
            "no-vault",
            "{cmd}"
        );
    }
    // 빈 경로는 보관함보다 먼저 거절한다(옛 판 순서)
    assert_eq!(
        app.call("wiki_unlinked_mentions", json!({ "rel": "" }))
            .unwrap_err()["code"],
        "bad-path"
    );
}

#[test]
fn graph_pages_cover_the_whole_vault_but_raw() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = vault(tmp.path());
    let app = Harness::new(&tmp.path().join("data"), Some(&dir), true);
    let pages = app.call("wiki_list_graph_pages", json!({})).unwrap();
    let rels: Vec<&str> = pages
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["rel"].as_str().unwrap())
        .collect();
    assert!(
        rels.contains(&"wiki/a.md") && rels.contains(&"courses/c.md"),
        "{rels:?}"
    );
    assert!(
        !rels
            .iter()
            .any(|r| r.starts_with("raw/") || r.starts_with("templates/")),
        "{rels:?}"
    );
    let a = pages
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["rel"] == "wiki/a.md")
        .unwrap();
    assert_eq!(a["frontmatter"]["title"], "가나다");
    assert_eq!(a["links"][0]["target"], "b");
}

#[test]
fn lint_reports_structure_and_the_vault_kit_verdict() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = vault(tmp.path());
    let app = Harness::new(&tmp.path().join("data"), Some(&dir), true);
    let report = app.call("wiki_lint", json!({})).unwrap();
    let structure = report["structure"].as_array().unwrap();
    assert!(
        structure.contains(
            &json!({ "kind": "broken-link", "rel": "wiki/a.md", "line": 6, "target": "없음" })
        ),
        "{structure:?}"
    );
    assert!(
        structure.contains(&json!({ "kind": "no-outlinks", "rel": "wiki/b.md" })),
        "{structure:?}"
    );
    assert_eq!(report["verify"]["status"], "fail");
    let defects = report["verify"]["defects"].as_array().unwrap();
    assert!(
        defects.iter().any(|d| d
            .as_str()
            .unwrap()
            .starts_with("wiki/b.md:3 duplicate key `title`")),
        "{defects:?}"
    );
}

#[test]
fn lint_of_a_plain_folder_is_unavailable_and_needs_git() {
    let tmp = tempfile::tempdir().unwrap();
    let plain = tmp.path().join("plain");
    write(&plain, "note.md", "# note\n");
    let app = Harness::new(&tmp.path().join("data"), Some(&plain), true);
    let report = app.call("wiki_lint", json!({})).unwrap();
    assert_eq!(report["structure"], json!([]));
    assert_eq!(
        report["verify"],
        json!({ "status": "unavailable", "expected": ["wiki", "raw", "Clippings", "templates"] })
    );
    let no_git = Harness::new(&tmp.path().join("data2"), Some(&plain), false);
    assert_eq!(
        no_git.call("wiki_lint", json!({})).unwrap_err()["code"],
        "git-missing"
    );
}

#[test]
fn unlinked_mentions_of_a_page() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = vault(tmp.path());
    let app = Harness::new(&tmp.path().join("data"), Some(&dir), true);
    let found = app
        .call("wiki_unlinked_mentions", json!({ "rel": "wiki/a.md" }))
        .unwrap();
    assert_eq!(
        found,
        json!([{ "rel": "wiki/b.md", "title": "b", "line": 6, "term": "가나다", "snippet": "가나다 를 적는다." }])
    );
    // b 의 속성 블록은 같은 키 두 번이라 읽히지 않아 본문에 남는다 — 줄 번호는 그 블록부터 센다(옛 판과 같다)
    // 숨김·md 아닌 파일·없는 문서는 빈 목록
    for rel in [".obsidian/x.md", "wiki/a.txt", "wiki/none.md"] {
        assert_eq!(
            app.call("wiki_unlinked_mentions", json!({ "rel": rel }))
                .unwrap(),
            json!([]),
            "{rel}"
        );
    }
}
