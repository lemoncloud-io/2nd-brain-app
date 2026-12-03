//! 채팅 명령을 이름·인자로 불러 본다(AC-20) — 가짜 claude(`fake-claude/session`)로 질문이 `chat:event` 로 흐르고 대화가 저장되며,
//! 같은 대화는 켜 둔 프로세스 하나로 이어 묻고, 읽기 전용 질문은 보관함 허용 규칙이 있어도 쓰지 못하고, 멈춤·지우기가 세션을 정리하고,
//! 앱을 다시 켠 뒤 사라진 세션은 새 세션으로 다시 묻는지. 가짜 CLI 가 node 스크립트라 unix 에서만 돈다.
//! ui-hangul-ignore: 테스트 — 가짜 CLI 가 고르는 질문 글
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use doki_cli::resolve::Env;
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

struct Harness {
    _app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    events: Seen,
    logs: PathBuf,
}

impl Harness {
    /// 앱 데이터·보관함을 받는다 — 같은 폴더로 다시 만들면 앱을 다시 켠 것이다
    fn new(data: &Path, vault: Option<PathBuf>) -> Self {
        fs::write(
            data.join("settings.json"),
            json!({ "claudePath": fake_session() }).to_string(),
        )
        .unwrap();
        let logs = data.join("logs");
        fs::create_dir_all(&logs).unwrap();
        // 가짜 CLI 는 node 스크립트 — PATH 는 테스트 프로세스 것을 그대로(홈만 격리)
        let env: Env = [
            ("HOME".to_string(), data.to_string_lossy().into_owned()),
            (
                "PATH".to_string(),
                std::env::var("PATH").unwrap_or_default(),
            ),
            (
                "FAKE_CLAUDE_SPAWN_LOG".to_string(),
                logs.join("spawn.log").to_string_lossy().into_owned(),
            ),
            (
                "FAKE_CLAUDE_PID_LOG".to_string(),
                logs.join("pids.log").to_string_lossy().into_owned(),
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
        .with_folder_picker(move || vault.clone());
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
            logs,
        };
        h.call("vault_open", json!({}));
        h
    }

    fn call(&self, cmd: &str, args: Value) -> Value {
        self.try_call(cmd, args)
            .unwrap_or_else(|err| panic!("{cmd} rejected: {err:?}"))
    }

    fn try_call(&self, cmd: &str, args: Value) -> Result<Value, Value> {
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

    fn chat(&self, conversation: &str) -> Vec<Value> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, p)| e == events::CHAT_EVENT && p["conversationId"] == conversation)
            .map(|(_, p)| p["event"].clone())
            .collect()
    }

    /// 대화의 done 이 n 번 올 때까지 기다린다
    fn wait_done(&self, conversation: &str, n: usize) -> Vec<Value> {
        let start = Instant::now();
        loop {
            let seen = self.chat(conversation);
            if seen.iter().filter(|e| e["type"] == "done").count() >= n {
                return seen;
            }
            assert!(
                start.elapsed() < Duration::from_secs(15),
                "no done: {seen:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn ask(&self, question: &str, conversation: Option<&str>) -> String {
        let outcome = self.call(
            "chat_ask",
            json!({ "question": question, "conversationId": conversation, "context": null }),
        );
        assert_eq!(outcome["status"], "started", "{outcome}");
        outcome["conversationId"].as_str().unwrap().to_string()
    }

    fn spawned(&self) -> usize {
        fs::read_to_string(self.logs.join("spawn.log"))
            .unwrap_or_default()
            .lines()
            // 상태 확인(--version·auth status)은 빼고 켜 둔 세션만
            .filter(|l| l.contains("--input-format"))
            .count()
    }
}

/// 마지막 done 뒤 답 글 — 그 턴의 text 를 잇는다
fn last_answer(events: &[Value]) -> String {
    let dones: Vec<usize> = events
        .iter()
        .enumerate()
        .filter(|(_, e)| e["type"] == "done")
        .map(|(i, _)| i)
        .collect();
    let from = if dones.len() >= 2 {
        dones[dones.len() - 2] + 1
    } else {
        0
    };
    events[from..]
        .iter()
        .filter(|e| e["type"] == "text")
        .filter_map(|e| e["text"].as_str())
        .collect()
}

fn dirs() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let data = root.join("data");
    let vault = root.join("vault");
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(vault.join("wiki")).unwrap();
    fs::write(vault.join("wiki/a.md"), "# A\n\napple\n").unwrap();
    (tmp, data, vault)
}

#[test]
fn a_question_streams_its_answer_is_saved_and_follow_ups_share_one_process() {
    let (_tmp, data, vault) = dirs();
    let h = Harness::new(&data, Some(vault));
    let id = h.ask("안녕", None);
    let events = h.wait_done(&id, 1);
    // git 없는 앱(노트 쓰기 창구 없음)이라 질문은 읽기 전용 턴 — 안내 한 줄 뒤 질문 줄
    let first = last_answer(&events);
    assert!(
        first.starts_with("답: 이번 질문에는 파일을 쓰거나 고치지 마라"),
        "{first}"
    );
    assert!(first.ends_with("\n질문: 안녕"), "{first}");
    let tail: Vec<&str> = events
        .iter()
        .rev()
        .take(2)
        .map(|e| e["type"].as_str().unwrap())
        .collect();
    assert_eq!(tail, ["done", "refs"], "refs then done, last: {events:?}");
    assert_eq!(
        events.last().unwrap(),
        &json!({"type": "done", "ok": true, "canceled": false})
    );

    assert_eq!(h.ask("또", Some(&id)), id);
    let second = last_answer(&h.wait_done(&id, 2));
    assert!(second.ends_with("\n질문: 또"), "{second}");
    assert_eq!(h.spawned(), 1, "one process for the conversation");

    let listed = h.call("chat_list", json!({}));
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(listed[0]["title"], "안녕");
    let loaded = h.call("chat_load", json!({ "conversationId": id }));
    let messages = loaded["messages"].as_array().unwrap();
    let said: Vec<(&str, &str)> = messages
        .iter()
        .map(|m| (m["role"].as_str().unwrap(), m["text"].as_str().unwrap()))
        .collect();
    assert_eq!(
        said,
        [
            ("user", "안녕"),
            ("assistant", first.as_str()),
            ("user", "또"),
            ("assistant", second.as_str())
        ]
    );
    assert_eq!(loaded["permission"], Value::Null);
}

#[test]
fn a_chat_question_cannot_write_even_when_the_vault_rules_allow_it() {
    let (_tmp, data, vault) = dirs();
    let h = Harness::new(&data, Some(vault.clone()));
    let id = h.ask("허용 규칙으로 써", None);
    assert_eq!(last_answer(&h.wait_done(&id, 1)), "막힘");
    assert!(!vault.join("notes/allowed.md").exists());
}

#[test]
fn stopping_keeps_a_stopped_mark_and_removing_ends_the_session() {
    let (_tmp, data, vault) = dirs();
    let h = Harness::new(&data, Some(vault));
    let id = h.ask("조용히", None);
    // 턴이 CLI 에 닿을 때까지 — 세션 id 가 저장되면 사용자 메시지가 갔다
    let start = Instant::now();
    while fs::read_to_string(h.logs.join("pids.log"))
        .unwrap_or_default()
        .is_empty()
    {
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(300));
    h.call("chat_stop", json!({ "conversationId": id }));
    let events = h.wait_done(&id, 1);
    assert_eq!(
        events.last().unwrap(),
        &json!({"type": "done", "ok": false, "canceled": true})
    );
    let loaded = h.call("chat_load", json!({ "conversationId": id }));
    assert_eq!(loaded["messages"][1]["text"], "(멈춤)");

    assert_eq!(
        h.call("chat_remove", json!({ "conversationId": id })),
        json!(true)
    );
    assert_eq!(h.call("chat_list", json!({})), json!([]));
    let pid: i32 = fs::read_to_string(h.logs.join("pids.log"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let start = Instant::now();
    while nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_ok() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "claude {pid} kept running"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_session_lost_across_restarts_is_asked_again_fresh() {
    let (_tmp, data, vault) = dirs();
    let id = {
        let h = Harness::new(&data, Some(vault.clone()));
        let id = h.ask("안녕", None);
        h.wait_done(&id, 1);
        id
    };
    // 앱을 다시 켰더니 CLI 쪽 세션이 사라졌다
    let chats = data.join("chats");
    let dir = fs::read_dir(&chats)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let file = dir.join(format!("{id}.json"));
    let mut saved: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(saved["sessionId"], "sess-fake");
    saved["sessionId"] = json!("gone");
    fs::write(&file, saved.to_string()).unwrap();

    let h = Harness::new(&data, Some(vault));
    assert_eq!(h.ask("다시", Some(&id)), id);
    let events = h.wait_done(&id, 1);
    assert!(
        events.contains(&json!({"type": "notice", "notices": ["resume-failed"]})),
        "{events:?}"
    );
    assert!(
        !events
            .iter()
            .any(|e| e["type"] == "engine-fail" || e["type"] == "error"),
        "{events:?}"
    );
    let answer = last_answer(&events);
    assert!(
        answer.starts_with("답: ") && !answer.contains("(이어짐)"),
        "{answer}"
    );
}

#[test]
fn skills_and_refusals() {
    let (_tmp, data, vault) = dirs();
    let h = Harness::new(&data, Some(vault));
    let skills = h.call("chat_skills", json!({}));
    assert_eq!(
        skills,
        json!({"status": "ready", "skills": [
            {"name": "pdf2md-ingest"},
            {"name": "vault-reach", "description": "보관함에서 찾는다"}
        ]})
    );
    let bad = "../../escape-0000000000000000000000000";
    assert_eq!(
        h.call(
            "chat_regenerate",
            json!({ "conversationId": bad, "context": null })
        ),
        json!({"status": "failed", "reason": {"kind": "no-conversation"}})
    );
    assert_eq!(
        h.call("chat_load", json!({ "conversationId": bad })),
        Value::Null
    );
    let unknown = "00000000-0000-4000-8000-000000000000";
    assert_eq!(
        h.call("chat_compact", json!({ "conversationId": unknown })),
        json!({"status": "failed", "reason": {"kind": "no-conversation"}})
    );

    let (_tmp2, data2, _vault2) = dirs();
    let none = Harness::new(&data2, None);
    assert_eq!(
        none.call(
            "chat_ask",
            json!({ "question": "q", "conversationId": null, "context": null })
        ),
        json!({"status": "failed", "reason": {"kind": "no-vault"}})
    );
}

#[test]
fn answer_without_session_is_refused() {
    let (_tmp, data, vault) = dirs();
    let h = Harness::new(&data, Some(vault));
    // 이 보관함의 대화가 아니면 조용히 끝나지 않는다 — 엔진이 계속 기다리니 화면이 카드를 되살린다
    let unknown = "00000000-0000-4000-8000-000000000000";
    let refused = h.try_call(
        "chat_answer_permission",
        json!({ "conversationId": unknown, "requestId": "x", "answer": "allow" }),
    );
    assert_eq!(
        refused.expect_err("refused")["code"],
        "permission-undelivered"
    );

    // 보관함이 열려 있지 않아도 같다
    let (_tmp2, data2, _vault2) = dirs();
    let none = Harness::new(&data2, None);
    let refused = none.try_call(
        "chat_answer_permission",
        json!({ "conversationId": unknown, "requestId": "x", "answer": "deny" }),
    );
    assert_eq!(
        refused.expect_err("refused")["code"],
        "permission-undelivered"
    );
}
