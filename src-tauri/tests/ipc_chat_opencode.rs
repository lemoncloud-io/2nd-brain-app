//! opencode 로 채팅 명령을 불러 본다 — 설정 엔진이 opencode 면 켜 둔 세션이 `opencode serve`(127.0.0.1·비밀번호)로 열리고, 질문이
//! `chat:event` 로 흐르며 같은 대화는 같은 서버로 이어 묻는지, 감지한 ollama 모델이 provider 로 덧씌워지는지, 대화를 지우면 서버가 끝나는지. 가짜 CLI 가 node 스크립트라 unix 에서만 돈다.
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

/// `/api/tags` 만 답하는 가짜 ollama — 도구 모델 하나
fn fake_ollama() -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let body = r#"{"models":[{"name":"qwen3:4b","capabilities":["tools"]}]}"#;
            let reply = format!(
                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    url
}

fn fake_session() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../test/fixtures/fake-opencode/session/opencode")
}

struct Harness {
    _app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    events: Seen,
    logs: PathBuf,
}

impl Harness {
    fn new(data: &Path, vault: PathBuf) -> Self {
        fs::write(
            data.join("settings.json"),
            json!({ "engine": "opencode" }).to_string(),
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
                "OPENCODE_CLI_PATH".to_string(),
                fake_session().to_string_lossy().into_owned(),
            ),
            ("FAKE_OPENCODE_SPAWN_LOG".to_string(), path("spawn.log")),
            ("FAKE_OPENCODE_PID_LOG".to_string(), path("pids.log")),
            ("DOKI_OLLAMA_URL".to_string(), fake_ollama()),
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

    fn wait_done(&self, conversation: &str, n: usize) -> Vec<Value> {
        let start = Instant::now();
        loop {
            let seen: Vec<Value> = self
                .events
                .lock()
                .unwrap()
                .iter()
                .filter(|(e, p)| e == events::CHAT_EVENT && p["conversationId"] == conversation)
                .map(|(_, p)| p["event"].clone())
                .collect();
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
}

#[test]
fn an_opencode_chat_runs_in_one_local_server() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let (data, vault) = (root.join("data"), root.join("vault"));
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(vault.join("wiki")).unwrap();
    fs::write(vault.join("wiki/a.md"), "# A\n\napple\n").unwrap();
    let h = Harness::new(&data, vault);
    // 상태 확인이 ollama 를 감지한다 — 그 뒤 켜는 서버에 provider 가 덧씌워진다
    h.call("engine_get_status", json!({}));
    // 모델 고르기 목록 — CLI 목록 + 감지한 ollama 모델
    assert_eq!(
        h.call("engine_list_models", json!({})),
        json!(["opencode/big-pickle", "ollama/qwen3:4b"])
    );

    let id = h.ask("안녕", None);
    let first = h.wait_done(&id, 1);
    assert!(
        first
            .iter()
            .any(|e| e["type"] == "text" && e["text"] == "안녕"),
        "{first:?}"
    );
    h.ask("안녕", Some(&id));
    let both = h.wait_done(&id, 2);
    assert_eq!(
        both.iter()
            .filter(|e| e["type"] == "done" && e["ok"] == true)
            .count(),
        2,
        "{both:?}"
    );

    // 켜 둔 서버 하나 — 127.0.0.1 에만, 비밀번호와 함께
    let spawns: Vec<Value> = h
        .log("spawn.log")
        .iter()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(spawns.len(), 1, "{spawns:?}");
    assert_eq!(spawns[0]["args"][0], "serve");
    assert!(spawns[0]["args"].to_string().contains("127.0.0.1"));
    assert!(
        spawns[0]["password"]
            .as_str()
            .is_some_and(|p| p.len() >= 32)
    );
    assert_eq!(h.log("pids.log").len(), 1);
    // 로컬 모델은 설정 덧씌우기로만 — 앱 내부 환경 변수는 CLI 에 닿지 않는다
    assert_eq!(
        spawns[0]["config"]["provider"]["ollama"]["models"]["qwen3:4b"]["name"],
        "qwen3:4b"
    );
    assert_eq!(spawns[0]["localLeak"], Value::Null);
    // 대화를 지우면 켜 둔 opencode 서버도 끝난다
    let pid: u32 = h.log("pids.log")[0].parse().unwrap();
    h.call("chat_remove", json!({ "conversationId": id }));
    let deadline = Instant::now() + Duration::from_secs(5);
    while doki_engine::process::is_alive(pid) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!doki_engine::process::is_alive(pid));
}
