//! 보관함 만들기·첫 실행 보관함·보관함으로 쓰기·문서 기록 명령을 이름·인자로 불러 본다(AC-12).
//! 폴더 고르기 창은 정해 둔 폴더로, git·뼈대는 레포에 있는 것으로. ui-hangul-ignore: 테스트 주석

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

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

fn skeleton() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../resources/vault-kit/projects/2nd-brain-app/vault-skeleton")
}

fn harness(data: &Path, pick: Option<PathBuf>, parent: Option<PathBuf>) -> Harness {
    let events: Seen = Arc::default();
    let seen = events.clone();
    let state = AppState::new(
        SettingsStore::new(data),
        AppInfo::current("0"),
        move |event, payload| seen.lock().unwrap().push((event.to_string(), payload)),
    )
    .with_git(Some(git()))
    .with_folder_picker(move || pick.clone())
    .with_skeleton(Some(skeleton()))
    .with_vault_parent(parent);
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
                url: "tauri://localhost".parse().unwrap(),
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
fn run(git: &Git, dir: &Path, args: &[&str]) -> String {
    git.run(dir, args).unwrap().trim().to_string()
}

#[test]
fn creating_a_vault_in_a_picked_folder_opens_it_with_the_template_and_the_first_answer() {
    let git = git();
    let docs = tempfile::tempdir().unwrap();
    fs::write(docs.path().join("memo.txt"), "x").unwrap();
    let data = tempfile::tempdir().unwrap();
    let h = harness(data.path(), Some(docs.path().to_path_buf()), None);
    // 보관함이 생기기 전에 받아 둔 첫 질문 답
    h.call(
        "settings_set_onboarding_purpose",
        json!({ "text": "논문 정리" }),
    )
    .unwrap();
    let status = h
        .call("vault_create", json!({ "template": "reading" }))
        .unwrap();
    let dir = docs.path().join("2nd-brain");
    assert_eq!(status["vaultDir"], json!(dir.to_string_lossy()), "{status}");
    assert_eq!(
        (status["valid"].clone(), status["kind"].clone()),
        (json!(true), json!("full"))
    );
    assert!(dir.join("wiki/topics/books.md").is_file());
    assert!(
        fs::read_to_string(dir.join("purpose.md"))
            .unwrap()
            .contains("- 논문 정리")
    );
    assert_eq!(
        run(&git, &dir, &["log", "--format=%s"]),
        "chore: set vault purpose\nchore: create vault"
    );
    // 옮긴 답은 설정에서 지운다
    assert_eq!(
        h.call("settings_get_onboarding_purpose", json!({}))
            .unwrap(),
        Value::Null
    );
    assert!(!h.changed().is_empty(), "tabs reread the new vault");
    // 고른 폴더(문서 폴더)의 원래 파일은 그대로
    assert_eq!(
        fs::read_to_string(docs.path().join("memo.txt")).unwrap(),
        "x"
    );
}

#[test]
fn creating_reports_what_went_wrong_and_keeps_the_open_vault() {
    let data = tempfile::tempdir().unwrap();
    let picked = tempfile::tempdir().unwrap();
    let h = harness(data.path(), Some(picked.path().to_path_buf()), None);
    let status = h
        .call("vault_create", json!({ "template": "nope" }))
        .unwrap();
    assert_eq!(status["error"]["code"], "setup-failed");
    assert_eq!(
        status["error"]["reason"],
        json!({ "kind": "unknown-template", "name": "nope" })
    );
    assert_eq!(status["vaultDir"], Value::Null);
    // 빈 폴더라 그 자리를 쓰려 했고, 아무것도 쓰지 않았다
    assert_eq!(fs::read_dir(picked.path()).unwrap().count(), 0);
    // 고르기를 취소하면 그대로
    let cancel = harness(data.path(), None, None);
    assert_eq!(
        cancel
            .call("vault_create", json!({ "template": null }))
            .unwrap()["error"],
        Value::Null
    );
}

#[test]
fn the_first_run_vault_goes_inside_the_documents_folder_on_this_computer_only() {
    let git = git();
    let docs = tempfile::tempdir().unwrap();
    let parent = docs.path().join("Documents");
    let data = tempfile::tempdir().unwrap();
    let h = harness(data.path(), None, Some(parent.clone()));
    let status = h
        .call("vault_create_starter", json!({ "pickParent": false }))
        .unwrap();
    let dir = parent.join("2nd-brain");
    assert_eq!(status["vaultDir"], json!(dir.to_string_lossy()), "{status}");
    assert_eq!(status["starter"], json!({ "via": "local" }));
    assert_eq!(
        run(&git, &dir, &["log", "--format=%s"]),
        "chore: create vault"
    );
    assert_eq!(run(&git, &dir, &["remote"]), "", "no GitHub before s19");
    // 한 번 더 만들면 옆에 -2
    let again = h
        .call("vault_create_starter", json!({ "pickParent": false }))
        .unwrap();
    assert_eq!(
        again["vaultDir"],
        json!(parent.join("2nd-brain-2").to_string_lossy())
    );
    // 둘 곳을 모르면 사유
    let none = harness(data.path(), None, None);
    assert_eq!(
        none.call("vault_create_starter", json!({ "pickParent": false }))
            .unwrap()["error"],
        json!({ "code": "parent-failed", "path": "" })
    );
}

#[test]
fn an_open_plain_folder_becomes_a_vault_without_changing_its_notes() {
    let git = git();
    let notes = tempfile::tempdir().unwrap();
    let d = notes.path();
    fs::create_dir_all(d.join(".obsidian")).unwrap();
    fs::write(d.join(".obsidian/app.json"), "{}").unwrap();
    fs::write(d.join("Home.md"), "# 홈\n").unwrap();
    fs::create_dir_all(d.join("wiki")).unwrap();
    fs::write(d.join("wiki/INDEX.md"), "# 내 목차\n").unwrap();
    let data = tempfile::tempdir().unwrap();
    let h = harness(data.path(), Some(d.to_path_buf()), None);
    // 아직 아무 폴더도 열지 않았다 — 쓸 대상이 없다
    assert_eq!(
        h.call("vault_adopt", json!({})).unwrap()["error"],
        json!({ "code": "pick-adopt-first" })
    );
    assert_eq!(
        h.call("vault_adopt_preview", json!({})).unwrap(),
        Value::Null
    );
    let opened = h.call("vault_open", json!({})).unwrap();
    assert_eq!(opened["kind"], "generic");
    let preview = h.call("vault_adopt_preview", json!({})).unwrap();
    // 노트 = 숨김·양식 폴더 밖의 md(wiki/INDEX.md 도 그 사람 노트다)
    assert_eq!(preview["notes"], 2);
    assert!(
        preview["kept"]
            .as_array()
            .unwrap()
            .contains(&json!("wiki/INDEX.md"))
    );
    assert!(!d.join(".git").exists(), "the preview writes nothing");
    let adopted = h.call("vault_adopt", json!({})).unwrap();
    assert_eq!(adopted["kind"], "full", "{adopted}");
    assert_eq!(
        adopted["adopted"],
        json!({ "queued": 2, "kept": ["wiki/INDEX.md"] })
    );
    assert_eq!(
        fs::read_to_string(d.join("wiki/INDEX.md")).unwrap(),
        "# 내 목차\n"
    );
    assert_eq!(
        fs::read_to_string(d.join("Clippings/Home.md")).unwrap(),
        "# 홈\n"
    );
    assert_eq!(run(&git, d, &["log", "--format=%s"]), "chore: adopt vault");
    // 이미 보관함이면 대상이 없다
    assert_eq!(
        h.call("vault_adopt", json!({})).unwrap()["error"],
        json!({ "code": "pick-adopt-first" })
    );
}

#[test]
fn document_history_lists_versions_and_reads_one_back_for_restoring() {
    let docs = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let h = harness(data.path(), Some(docs.path().to_path_buf()), None);
    h.call("vault_create", json!({ "template": null })).unwrap();
    let page = h
        .call("wiki_read_page", json!({ "rel": "wiki/INDEX.md" }))
        .unwrap();
    let first = page["text"].as_str().unwrap().to_string();
    h.call(
        "wiki_write_page",
        json!({ "rel": "wiki/INDEX.md", "text": "# 바꿈\n", "baseHash": page["hash"] }),
    )
    .unwrap();
    let history = h
        .call("wiki_doc_history", json!({ "rel": "wiki/INDEX.md" }))
        .unwrap();
    let versions = history["versions"].as_array().unwrap();
    assert_eq!(versions.len(), 2, "{history}");
    assert_eq!(
        (history["recorded"].clone(), versions[0]["kind"].clone()),
        (json!(true), json!("app"))
    );
    let old = versions[1]["rev"].as_str().unwrap();
    // 되돌리기 = 그 버전 글을 같은 저장 길로
    let text = h
        .call("wiki_doc_at", json!({ "rel": "wiki/INDEX.md", "rev": old }))
        .unwrap();
    assert_eq!(text, json!(first));
    // 기록에 없는 값·보관함 밖·숨김 경로는 거절
    let missing = h
        .call(
            "wiki_doc_at",
            json!({ "rel": "wiki/INDEX.md", "rev": "HEAD" }),
        )
        .unwrap_err();
    assert_eq!(missing["code"], "version-missing");
    for rel in ["../x.md", ".git/config", "wiki/pic.png"] {
        let refused = h
            .call("wiki_doc_history", json!({ "rel": rel }))
            .unwrap_err();
        assert_eq!(refused["code"], "bad-path", "{rel}");
    }
}
