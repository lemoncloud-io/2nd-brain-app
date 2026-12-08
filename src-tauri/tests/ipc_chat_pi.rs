//! pi 로 채팅 명령을 불러 본다 — 설정 엔진이 pi 면 켜 둔 세션이 `pi --mode rpc` 로 열리고(엔진 이름 분기), 질문이 `chat:event` 로
//! 흐르며 같은 대화는 같은 프로세스로 이어 묻는지, 승인 묻기 확장이 앱 데이터 폴더에 쓰이는지. 가짜 CLI 가 node 스크립트라 unix 에서만 돈다.
//! ui-hangul-ignore: 테스트 — 가짜 CLI 가 고르는 질문 글
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use doki_cli::resolve::Env;
use doki_engine::pi::PI_EXTENSION_FILE;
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
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test/fixtures/fake-pi/session/pi")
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
            json!({ "engine": "pi" }).to_string(),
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
                "PI_CLI_PATH".to_string(),
                fake_session().to_string_lossy().into_owned(),
            ),
            ("FAKE_PI_SPAWN_LOG".to_string(), path("spawn.log")),
            ("FAKE_PI_PID_LOG".to_string(), path("pids.log")),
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
fn a_pi_chat_runs_in_one_rpc_process_with_the_approval_extension() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let (data, vault) = (root.join("data"), root.join("vault"));
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(vault.join("wiki")).unwrap();
    fs::write(vault.join("wiki/a.md"), "# A\n\napple\n").unwrap();
    let h = Harness::new(&data, vault);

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

    // 켜 둔 세션 하나 — rpc 로, 앱 데이터 폴더의 확장으로
    let sessions: Vec<Vec<String>> = h
        .log("spawn.log")
        .iter()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(sessions.len(), 1, "{sessions:?}");
    assert_eq!(&sessions[0][..2], ["--mode", "rpc"]);
    let ext = data.join(PI_EXTENSION_FILE);
    assert!(ext.is_file());
    assert!(sessions[0].contains(&ext.to_string_lossy().into_owned()));
    assert_eq!(h.log("pids.log").len(), 1);
    // 대화를 지우면 켜 둔 pi 도 끝난다
    let pid: u32 = h.log("pids.log")[0].parse().unwrap();
    h.call("chat_remove", json!({ "conversationId": id }));
    let deadline = Instant::now() + Duration::from_secs(5);
    while doki_engine::process::is_alive(pid) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!doki_engine::process::is_alive(pid));
}
