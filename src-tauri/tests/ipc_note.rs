//! 노트 쓰기 명령을 이름·인자로 불러 본다(AC-22) — 가짜 claude(`fake-claude/session`)가 쓰는 턴에 노트를 쓰면
//! 노트 범위 밖 변경은 되돌리고 `note:` 커밋 하나를 남기며, 변경 카드가 끝 알림보다 먼저 오고, 카드 되돌리기·고친 곳 하나
//! 되돌리기가 `undo:` 커밋을 남기는지(다른 고친 곳은 그대로). 뼈대 없는 폴더는 읽기 전용으로 답하고 그 이유를 알린다.
//! 가짜 CLI 가 node 스크립트라 unix 에서만 돈다. ui-hangul-ignore: 테스트 — 가짜 CLI 가 고르는 질문 글
#![cfg(unix)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use doki_cli::resolve::Env;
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

fn fake_session() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test/fixtures/fake-claude/session/claude")
}

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources/git")
        .join(host_target());
    let empty = std::env::temp_dir().join("doki-ipc-note-empty.gitconfig");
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
    events: Seen,
}

impl Harness {
    fn new(data: &Path, vault: PathBuf) -> Self {
        fs::write(
            data.join("settings.json"),
            json!({ "claudePath": fake_session() }).to_string(),
        )
        .unwrap();
        let env: Env = [
            ("HOME".to_string(), data.to_string_lossy().into_owned()),
            (
                "PATH".to_string(),
                std::env::var("PATH").unwrap_or_default(),
            ),
            (
                "FAKE_CLAUDE_CONTROL_LOG".to_string(),
                data.join("control.log").to_string_lossy().into_owned(),
            ),
        ]
        .into_iter()
        .collect();
        let events: Seen = Arc::default();
        let sink = Arc::clone(&events);
        let state = AppState::new(
            SettingsStore::new(data),
            AppInfo::current("0"),
            move |e, p| sink.lock().unwrap().push((e.to_string(), p)),
        )
        .with_base_env(env)
        .with_git(Some(git()))
        .with_folder_picker(move || Some(vault.clone()));
        let app = mock_builder()
            .manage(state)
            .invoke_handler(specta_builder::<MockRuntime>().invoke_handler())
            .build(mock_context(noop_assets()))
            .expect("mock app");
        let window = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("main window");
        let h = Self {
            _app: app,
            window,
            events,
        };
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

    fn chat(&self, conversation: &str) -> Vec<Value> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, p)| e == events::CHAT_EVENT && p["conversationId"] == conversation)
            .map(|(_, p)| p["event"].clone())
            .collect()
    }

    /// 질문 하나를 편집 허용 모드로 묻고 done 까지 기다린다 — 그 대화의 이벤트 전부
    fn ask_done(&self, question: &str) -> (String, Vec<Value>) {
        let outcome = self.call(
            "chat_ask",
            json!({
                "question": question,
                "conversationId": null,
                "context": { "permissionMode": "edits" }
            }),
        );
        assert_eq!(outcome["status"], "started", "{outcome}");
        let id = outcome["conversationId"].as_str().unwrap().to_string();
        let start = Instant::now();
        loop {
            let seen = self.chat(&id);
            if seen.iter().any(|e| e["type"] == "done") {
                return (id, seen);
            }
            assert!(
                start.elapsed() < Duration::from_secs(15),
                "no done: {seen:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// 뼈대로 만든 보관함 — 앱 데이터 폴더와 함께
fn full_vault(git: &Git) -> (tempfile::TempDir, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let data = root.join("data");
    let vault = root.join("vault");
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(&vault).unwrap();
    let skeleton = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../resources/vault-kit/projects/doki-app/vault-skeleton");
    doki_vault::create_vault(git, &vault, &skeleton, None).expect("create vault");
    (tmp, data, vault)
}

fn subject(git: &Git, vault: &Path) -> String {
    git.run(vault, &["log", "-1", "--format=%s"])
        .unwrap()
        .trim()
        .to_string()
}

fn dirty(git: &Git, vault: &Path) -> String {
    git.run(vault, &["status", "--porcelain"]).unwrap()
}

/// 이벤트 중 변경 카드 — 끝 알림보다 먼저 와야 한다
fn card_before_done(events: &[Value]) -> Value {
    let at = |kind: &str| events.iter().position(|e| e["type"] == kind);
    let (card, done) = (at("changes"), at("done"));
    assert!(
        card.is_some() && card < done,
        "changes before done: {events:?}"
    );
    events[card.unwrap()]["changes"].clone()
}

#[test]
fn a_note_is_committed_strays_are_reverted_and_the_card_undoes_it() {
    let git = git();
    let (_tmp, data, vault) = full_vault(&git);
    let h = Harness::new(&data, vault.clone());
    let (id, events) = h.ask_done("노트 만들기");
    // 쓰는 턴이다 — 세션이 고른 편집 허용 모드로 바뀐다(읽기 전용 턴은 기본 모드에 머문다)
    let control = fs::read_to_string(data.join("control.log")).unwrap_or_default();
    assert!(
        control
            .lines()
            .any(|l| l == "set_permission_mode acceptEdits"),
        "{control}"
    );
    let card = card_before_done(&events);
    let files = card["files"].as_array().unwrap();
    assert_eq!(files.len(), 1, "{card}");
    assert_eq!(files[0]["rel"], "outputs/note.md");
    assert_eq!(files[0]["kind"], "created");
    assert_eq!(files[0]["tracked"], true);
    // 노트 범위 밖에 쓴 것은 지우고 카드에 한 줄로 남긴다
    assert!(!vault.join("wiki/stray.md").exists());
    assert!(
        card["blocked"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["rel"] == "wiki/stray.md"),
        "{card}"
    );
    assert!(
        subject(&git, &vault).starts_with("note: "),
        "{}",
        subject(&git, &vault)
    );
    assert_eq!(dirty(&git, &vault), "");
    let change_id = card["id"].as_str().unwrap().to_string();

    // 이번 답 기준 "바뀐 곳" — 새로 만든 노트는 전부 더한 줄
    let changed = h.call(
        "chat_doc_changes",
        json!({ "rel": "outputs/note.md", "since": { "kind": "change", "id": change_id } }),
    );
    assert_eq!(changed["status"], "ready", "{changed}");
    assert_eq!(changed["added"], json!([{ "from": 1, "to": 3 }]));

    // 저장된 대화에도 카드가 붙어 있다
    let loaded = h.call("chat_load", json!({ "conversationId": id }));
    let saved = loaded["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|m| m.get("changes"))
        .cloned()
        .expect("card in the saved chat");
    assert_eq!(saved["id"], change_id.as_str());

    let undone = h.call(
        "chat_undo_changes",
        json!({ "conversationId": id, "changeId": change_id }),
    );
    assert_eq!(undone["status"], "done", "{undone}");
    assert_eq!(undone["changes"]["undone"], true);
    assert!(!vault.join("outputs/note.md").exists());
    assert!(
        subject(&git, &vault).starts_with("undo: "),
        "{}",
        subject(&git, &vault)
    );
    assert_eq!(dirty(&git, &vault), "");
    let reloaded = h.call("chat_load", json!({ "conversationId": id }));
    let card = reloaded["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|m| m.get("changes"))
        .cloned()
        .unwrap();
    assert_eq!(card["undone"], true, "{card}");

    // 다른 대화의 카드로는 되돌리지 못한다
    let other = h.call(
        "chat_undo_changes",
        json!({ "conversationId": "00000000-0000-4000-8000-000000000000", "changeId": change_id }),
    );
    assert_eq!(other, json!({ "status": "failed", "reason": "gone" }));
}

#[test]
fn rejecting_one_hunk_leaves_the_other_and_commits_the_undo() {
    let git = git();
    let (_tmp, data, vault) = full_vault(&git);
    fs::create_dir_all(vault.join("outputs")).unwrap();
    fs::write(vault.join("outputs/plan.md"), "a\nb\nc\nd\ne\n").unwrap();
    // 추적하는 노트 — 되돌리기가 커밋으로 남는다(추적 안 된 노트는 스냅샷으로 되돌리고 커밋하지 않는다)
    git.run(&vault, &["add", "outputs/plan.md"]).unwrap();
    git.run(
        &vault,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-m",
            "seed",
        ],
    )
    .unwrap();
    let h = Harness::new(&data, vault.clone());
    let (id, events) = h.ask_done("노트 다듬기");
    let card = card_before_done(&events);
    assert_eq!(card["files"][0]["rel"], "outputs/plan.md", "{card}");
    assert_eq!(card["files"][0]["kind"], "edited");
    assert_eq!(card["files"][0]["tracked"], true);
    assert!(
        subject(&git, &vault).starts_with("note: "),
        "{}",
        subject(&git, &vault)
    );
    assert_eq!(
        fs::read_to_string(vault.join("outputs/plan.md")).unwrap(),
        "A\nb\nc\nd\nE\n"
    );
    let change_id = card["id"].as_str().unwrap();

    let review = h.call(
        "chat_review_change",
        json!({ "conversationId": id, "changeId": change_id, "rel": "outputs/plan.md" }),
    );
    assert_eq!(review["status"], "ready", "{review}");
    assert_eq!(
        review["hunks"],
        json!([
            { "line": 1, "removed": ["a"], "added": ["A"] },
            { "line": 5, "removed": ["e"], "added": ["E"] }
        ])
    );
    let hash = review["hash"].as_str().unwrap();

    // 낡은 해시는 막는다 — 그 사이 문서가 바뀌었다고 본다
    let stale = h.call(
        "chat_reject_hunk",
        json!({ "conversationId": id, "changeId": change_id, "rel": "outputs/plan.md", "index": 0, "hash": "stale" }),
    );
    assert_eq!(stale, json!({ "status": "failed", "reason": "moved" }));

    let rejected = h.call(
        "chat_reject_hunk",
        json!({ "conversationId": id, "changeId": change_id, "rel": "outputs/plan.md", "index": 0, "hash": hash }),
    );
    assert_eq!(rejected["status"], "done", "{rejected}");
    assert_eq!(
        fs::read_to_string(vault.join("outputs/plan.md")).unwrap(),
        "a\nb\nc\nd\nE\n",
        "only the first hunk went back"
    );
    assert_eq!(
        rejected["review"]["hunks"],
        json!([{ "line": 5, "removed": ["e"], "added": ["E"] }])
    );
    assert!(
        subject(&git, &vault).starts_with("undo: "),
        "{}",
        subject(&git, &vault)
    );
    assert_eq!(dirty(&git, &vault), "");
}

#[test]
fn a_folder_without_the_skeleton_answers_read_only_and_says_why() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let (data, vault) = (root.join("data"), root.join("vault"));
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(vault.join("wiki")).unwrap();
    fs::write(vault.join("wiki/a.md"), "# A\n").unwrap();
    let h = Harness::new(&data, vault.clone());
    let (_, events) = h.ask_done("노트 만들기");
    assert!(
        events.contains(&json!({ "type": "notice", "notices": ["readonly-generic"] })),
        "{events:?}"
    );
    assert!(events.iter().all(|e| e["type"] != "changes"), "{events:?}");
}

#[test]
fn a_permission_answered_twice_reaches_the_engine_once() {
    let git = git();
    let (_tmp, data, vault) = full_vault(&git);
    let h = Harness::new(&data, vault);
    // 쓰는 턴의 명령 실행 — 승인 카드가 뜬다
    let outcome = h.call(
        "chat_ask",
        json!({
            "question": "명령 실행",
            "conversationId": null,
            "context": { "permissionMode": "edits" }
        }),
    );
    assert_eq!(outcome["status"], "started", "{outcome}");
    let id = outcome["conversationId"].as_str().unwrap().to_string();
    let start = Instant::now();
    let request = loop {
        if let Some(card) = h.chat(&id).into_iter().find(|e| e["type"] == "permission") {
            break card["id"].as_str().unwrap().to_string();
        }
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "no permission card: {:?}",
            h.chat(&id)
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    let answer = json!({ "conversationId": id, "requestId": request, "answer": "allow" });
    assert_eq!(
        h.call("chat_answer_permission", answer.clone()),
        Value::Null
    );
    // 되살린 카드를 다시 눌러도(늦은 답) 실패가 아니고 엔진에 두 번 가지 않는다
    assert_eq!(h.call("chat_answer_permission", answer), Value::Null);
    let start = Instant::now();
    while !h.chat(&id).iter().any(|e| e["type"] == "done") {
        assert!(start.elapsed() < Duration::from_secs(15), "no done");
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(200));
    let seen = h.chat(&id);
    let texts: Vec<&str> = seen
        .iter()
        .filter(|e| e["type"] == "text")
        .filter_map(|e| e["text"].as_str())
        .collect();
    assert_eq!(texts, vec!["실행함"], "{seen:?}");
    assert_eq!(seen.iter().filter(|e| e["type"] == "done").count(), 1);
}
