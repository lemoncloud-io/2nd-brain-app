//! Codex 로 채팅 명령을 불러 본다(AC-21) — 가짜 codex(`fake-codex/session`)로 질문이 `chat:event` 로 흐르고 저장되며,
//! 같은 대화는 켜 둔 app-server 하나·thread 하나로 이어 묻고, 채팅 질문은 읽기 전용 sandbox 로 가고, 앱을 다시 켠 뒤 사라진
//! thread 는 새 thread 로 다시 묻는지, 멈춤·지우기가 프로세스를 끝내는지. 가짜 CLI 가 node 스크립트라 unix 에서만 돈다.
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
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test/fixtures/fake-codex/session/codex")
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
            json!({ "engine": "codex" }).to_string(),
        )
        .unwrap();
        let logs = data.join("logs");
        fs::create_dir_all(&logs).unwrap();
        let path = |name: &str| logs.join(name).to_string_lossy().into_owned();
        // 가짜 CLI 는 node 스크립트 — PATH 는 테스트 프로세스 것을 그대로(홈만 격리)
        let env: Env = [
            ("HOME".to_string(), data.to_string_lossy().into_owned()),
            (
                "PATH".to_string(),
                std::env::var("PATH").unwrap_or_default(),
            ),
            (
                "CODEX_CLI_PATH".to_string(),
                fake_session().to_string_lossy().into_owned(),
            ),
            ("FAKE_CODEX_SPAWN_LOG".to_string(), path("spawn.log")),
            ("FAKE_CODEX_REQUEST_LOG".to_string(), path("request.log")),
            ("FAKE_CODEX_PID_LOG".to_string(), path("pids.log")),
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

    fn log(&self, name: &str) -> Vec<String> {
        fs::read_to_string(self.logs.join(name))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    /// 켜 둔 세션만 — 상태 확인(--version·login status)은 뺀다
    fn spawned(&self) -> usize {
        self.log("spawn.log")
            .iter()
            .filter(|l| l.starts_with("app-server"))
            .count()
    }
}

/// 마지막 done 앞 턴의 답 글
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
fn a_codex_question_streams_is_saved_and_follow_ups_share_one_thread_read_only() {
    let (_tmp, data, vault) = dirs();
    let h = Harness::new(&data, Some(vault));
    let id = h.ask("안녕", None);
    let events = h.wait_done(&id, 1);
    let first = last_answer(&events);
    assert!(first.starts_with("답: "), "{first}");
    assert!(first.ends_with("질문: 안녕"), "{first}");
    assert_eq!(
        events.last().unwrap(),
        &json!({"type": "done", "ok": true, "canceled": false})
    );

    assert_eq!(h.ask("또", Some(&id)), id);
    let second = last_answer(&h.wait_done(&id, 2));
    assert!(
        second.ends_with("질문: 또") && !second.contains("(이어짐)"),
        "{second}"
    );
    assert_eq!(h.spawned(), 1, "one app-server for the conversation");
    let requests = h.log("request.log");
    let threads: Vec<&String> = requests
        .iter()
        .filter(|l| l.starts_with("thread/"))
        .collect();
    assert_eq!(threads.len(), 1, "one thread: {requests:?}");
    assert!(
        threads[0].starts_with("thread/start - read-only never "),
        "{}",
        threads[0]
    );
    // 노트 쓰기 전(s17)이라 채팅 질문은 늘 읽기 전용 sandbox
    let turns: Vec<&String> = requests
        .iter()
        .filter(|l| l.starts_with("turn/start"))
        .collect();
    assert_eq!(turns.len(), 2);
    assert!(
        turns.iter().all(|l| l.starts_with("turn/start readOnly")),
        "{turns:?}"
    );

    let loaded = h.call("chat_load", json!({ "conversationId": id }));
    let messages = loaded["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 4);
    assert_eq!(messages[3]["text"], second.as_str());
    // thread id 가 대화에 남는다 — 다시 켜면 이것으로 이어 붙인다
    let chats = data.join("chats");
    let dir = fs::read_dir(&chats)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let saved: Value =
        serde_json::from_str(&fs::read_to_string(dir.join(format!("{id}.json"))).unwrap()).unwrap();
    assert_eq!(saved["sessionId"], "thread-fake");
    assert_eq!(
        h.call("chat_skills", json!({})),
        json!({"status": "ready", "skills": []})
    );
}

#[test]
fn a_thread_lost_across_restarts_is_asked_again_fresh_and_a_kept_one_is_resumed() {
    let (_tmp, data, vault) = dirs();
    let id = {
        let h = Harness::new(&data, Some(vault.clone()));
        let id = h.ask("안녕", None);
        h.wait_done(&id, 1);
        id
    };
    {
        // 다시 켜도 thread 가 남아 있으면 이어 붙인다
        let h = Harness::new(&data, Some(vault.clone()));
        assert_eq!(h.ask("이어서", Some(&id)), id);
        let answer = last_answer(&h.wait_done(&id, 1));
        assert!(answer.ends_with("(이어짐)"), "{answer}");
    }
    let chats = data.join("chats");
    let dir = fs::read_dir(&chats)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let file = dir.join(format!("{id}.json"));
    let mut saved: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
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
    let loaded = h.call("chat_load", json!({ "conversationId": id }));
    assert_eq!(
        loaded["messages"].as_array().unwrap().len(),
        6,
        "earlier turns kept"
    );
}

#[test]
fn stopping_keeps_a_stopped_mark_and_removing_ends_the_app_server() {
    let (_tmp, data, vault) = dirs();
    let h = Harness::new(&data, Some(vault));
    let id = h.ask("조용히", None);
    let start = Instant::now();
    while !h
        .log("request.log")
        .iter()
        .any(|l| l.starts_with("turn/start"))
    {
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(200));
    h.call("chat_stop", json!({ "conversationId": id }));
    let events = h.wait_done(&id, 1);
    assert_eq!(
        events.last().unwrap(),
        &json!({"type": "done", "ok": false, "canceled": true})
    );
    assert!(h.log("request.log").iter().any(|l| l == "turn/interrupt"));
    let loaded = h.call("chat_load", json!({ "conversationId": id }));
    assert_eq!(loaded["messages"][1]["text"], "(멈춤)");

    assert_eq!(
        h.call("chat_remove", json!({ "conversationId": id })),
        json!(true)
    );
    let pid: i32 = h.log("pids.log")[0].trim().parse().unwrap();
    let start = Instant::now();
    while nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_ok() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "codex {pid} kept running"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}
