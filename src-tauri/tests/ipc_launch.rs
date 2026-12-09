//! 보관함이 선언한 도구 열기(launch) — 가짜 도구 서버(`test/fixtures/launch-server`)를 선언한 보관함에서
//! 입력칸 단추 명령이 확인 → 실행 → ready 로 흐르는지, 지문이 바뀌면 다시 묻는지, 이미 떠 있으면 묻지 않고 탭만 여는지,
//! 앱 종료 정리로 띄운 도구가 끝나는지. 가짜 서버가 node 스크립트라 unix 에서만 돈다.
//! ui-hangul-ignore: 테스트 주석
#![cfg(unix)]

use std::fs;
use std::net::TcpListener;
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
use tauri::{App, Manager, WebviewWindow, WebviewWindowBuilder};

type Seen = Arc<Mutex<Vec<(String, Value)>>>;

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test/fixtures/launch-server/server")
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// 가짜 도구를 `tools/fake` 에 두고 등록부에 선언한 보관함
fn vault(root: &Path, port: u16, extra: &str) -> PathBuf {
    let vault = root.join("vault");
    fs::create_dir_all(vault.join("tools/fake")).unwrap();
    fs::copy(fixture(), vault.join("tools/fake/server.js")).unwrap();
    declare(&vault, port, extra);
    vault
}

fn declare(vault: &Path, port: u16, extra: &str) {
    let registry = vault.join(doki_launch::REGISTRY_PATH);
    fs::create_dir_all(registry.parent().unwrap()).unwrap();
    fs::write(
        registry,
        format!(
            "viewers:\n  - id: fake\n    title: Fake tool\n    open:\n      kind: server\n      url: http://127.0.0.1:{port}/\n      ask: open the fake tool\n    run:\n      cwd: tools/fake\n      command: [node, server.js, --port, \"{port}\"{extra}]\n"
        ),
    )
    .unwrap();
}

struct Harness {
    app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    events: Seen,
    /// 도구 창으로 연 (주소, 제목)
    windows: Arc<Mutex<Vec<(String, String)>>>,
    vault: PathBuf,
    port: u16,
    _tmp: tempfile::TempDir,
}

/// 채팅 엔진 — None 이면 엔진 없음(단추 길만)
#[derive(Clone, Copy, PartialEq, Eq)]
enum Engine {
    None,
    Claude,
    Codex,
}

fn fake_engine(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../test/fixtures/fake-{name}/session/{name}"))
}

/// `cargo build -p doki-mcp` 가 놓은 실행 파일 — 시험 실행 파일(`target/<프로필>/deps/…`) 위 폴더
fn doki_mcp() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let bin = exe.parent().unwrap().parent().unwrap().join("doki-mcp");
    assert!(
        bin.is_file(),
        "{} is missing — run `cargo build -p doki-mcp` first",
        bin.display()
    );
    bin
}

impl Harness {
    fn new(extra: &str) -> Self {
        Self::with_engine(Engine::None, extra)
    }

    fn with_engine(engine: Engine, extra: &str) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let data = root.join("data");
        fs::create_dir_all(&data).unwrap();
        let port = free_port();
        let vault = vault(&root, port, extra);
        let mut env: Env = [
            ("HOME".to_string(), data.to_string_lossy().into_owned()),
            (
                "PATH".to_string(),
                std::env::var("PATH").unwrap_or_default(),
            ),
        ]
        .into_iter()
        .collect();
        let settings = match engine {
            Engine::None => json!({}),
            Engine::Claude => json!({ "claudePath": fake_engine("claude") }),
            Engine::Codex => {
                env.insert(
                    "CODEX_CLI_PATH".into(),
                    fake_engine("codex").to_string_lossy().into_owned(),
                );
                json!({ "engine": "codex" })
            }
        };
        fs::write(data.join("settings.json"), settings.to_string()).unwrap();
        let server = (engine != Engine::None).then(doki_mcp);
        let events: Seen = Arc::default();
        let sink = Arc::clone(&events);
        let picked = vault.clone();
        let windows: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
        let opened = Arc::clone(&windows);
        let state = AppState::new(
            SettingsStore::new(&data),
            AppInfo::current("0"),
            move |e, p| sink.lock().unwrap().push((e.to_string(), p)),
        )
        .with_base_env(env)
        .with_mcp_server(server)
        .with_folder_picker(move || Some(picked.clone()))
        .with_tool_window(move |url, title| {
            opened
                .lock()
                .unwrap()
                .push((url.to_string(), title.to_string()));
            Ok(())
        });
        let app = mock_builder()
            .manage(state)
            .invoke_handler(specta_builder::<MockRuntime>().invoke_handler())
            .build(mock_context(noop_assets()))
            .expect("mock app");
        let window = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("main window");
        let h = Self {
            app,
            window,
            events,
            windows,
            vault,
            port,
            _tmp: tmp,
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

    /// 거절된 명령의 실패 값(`CommandError`)
    fn call_err(&self, cmd: &str, args: Value) -> Value {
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
        .expect_err(cmd)
    }

    fn launches(&self) -> Vec<Value> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| e == events::LAUNCH_EVENT)
            .map(|(_, p)| p.clone())
            .collect()
    }

    /// 그 단계 이벤트가 n 번째로 올 때까지
    fn wait_phase(&self, phase: &str, n: usize) -> Value {
        let start = Instant::now();
        loop {
            let seen: Vec<Value> = self
                .launches()
                .into_iter()
                .filter(|e| e["phase"] == phase)
                .collect();
            if seen.len() >= n {
                return seen[n - 1].clone();
            }
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "no {phase} #{n}: {:?}",
                self.launches()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn phases(&self) -> Vec<String> {
        self.launches()
            .iter()
            .map(|e| e["phase"].as_str().unwrap().to_string())
            .collect()
    }

    fn open(&self) {
        self.open_id("fake");
    }

    fn open_id(&self, id: &str) {
        self.call("launch_open", json!({ "id": id, "path": null }));
    }

    fn answer(&self, confirm: &Value, allow: bool) {
        let ok = self.call(
            "launch_answer",
            json!({ "requestId": confirm["requestId"], "allow": allow }),
        );
        assert_eq!(ok, json!(true));
    }

    /// 채팅으로 묻는다 — 곧바로 돌아온다(대화 id)
    fn ask(&self, question: &str) -> Value {
        let outcome = self.call(
            "chat_ask",
            json!({ "question": question, "conversationId": null, "context": null }),
        );
        assert_eq!(outcome["status"], "started", "{outcome}");
        outcome["conversationId"].clone()
    }

    /// 그 대화의 done 까지 — 그 대화 이벤트 전부(글)
    fn answer_of(&self, conversation: &Value) -> String {
        let start = Instant::now();
        loop {
            let seen: Vec<Value> = self
                .events
                .lock()
                .unwrap()
                .iter()
                .filter(|(e, p)| e == events::CHAT_EVENT && p["conversationId"] == *conversation)
                .map(|(_, p)| p["event"].clone())
                .collect();
            if seen.iter().any(|e| e["type"] == "done") {
                return serde_json::to_string(&seen).unwrap();
            }
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "no done: {seen:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn launcher(&self) -> Arc<doki_lib::launcher::LaunchDesk> {
        self.app.state::<AppState>().launcher()
    }

    fn get(&self, path: &str) -> String {
        get(&format!("http://127.0.0.1:{}{path}", self.port))
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.launcher().stop_all();
    }
}

/// 아주 작은 http GET — 본문만
fn get(url: &str) -> String {
    use std::io::{Read, Write};
    let rest = url.strip_prefix("http://").unwrap();
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let mut stream = std::net::TcpStream::connect(host).unwrap();
    write!(stream, "GET {path} HTTP/1.0\r\nHost: {host}\r\n\r\n").unwrap();
    let mut text = String::new();
    stream.read_to_string(&mut text).unwrap();
    text.split_once("\r\n\r\n")
        .map(|(_, body)| body.to_string())
        .unwrap_or_default()
}

fn alive(pid: u32) -> bool {
    nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid as i32), None).is_ok()
}

#[test]
fn the_declared_tool_is_listed_for_the_composer() {
    let h = Harness::new("");
    let list = h.call("launch_list", json!({}));
    assert_eq!(list[0]["id"], "fake");
    assert_eq!(list[0]["ask"], "open the fake tool");
    assert_eq!(list[0]["runnable"], true);
}

#[test]
fn trust_is_asked_once_then_asked_again_after_the_script_changes() {
    let h = Harness::new("");
    h.open();
    let confirm = h.wait_phase("confirm", 1);
    assert_eq!(confirm["origin"], "button");
    assert_eq!(
        confirm["command"],
        json!(["node", "server.js", "--port", h.port.to_string()])
    );
    assert_eq!(confirm["cwd"], "tools/fake");
    h.answer(&confirm, true);
    let ready = h.wait_phase("ready", 1);
    assert_eq!(ready["url"], format!("http://127.0.0.1:{}/", h.port));
    assert_eq!(ready["alreadyRunning"], false);
    assert_eq!(h.phases(), ["confirm", "starting", "ready"]);
    assert_eq!(h.get("/"), "LAUNCH-SERVER /");

    // 같은 지문 — 끈 뒤 다시 열면 묻지 않는다
    h.launcher().stop_all();
    h.open();
    h.wait_phase("ready", 2);
    assert_eq!(
        h.phases(),
        ["confirm", "starting", "ready", "starting", "ready"]
    );

    // 실행 파일 내용이 바뀌면 다시 묻고, 거절하면 띄우지 않는다
    h.launcher().stop_all();
    let script = h.vault.join("tools/fake/server.js");
    let mut text = fs::read_to_string(&script).unwrap();
    text.push_str("// changed by a teammate\n");
    fs::write(&script, text).unwrap();
    h.open();
    let again = h.wait_phase("confirm", 2);
    h.answer(&again, false);
    h.wait_phase("declined", 1);
    assert!(h.launcher().running_pids().is_empty());
    assert!(std::net::TcpStream::connect(("127.0.0.1", h.port)).is_err());
}

#[test]
fn trust_is_not_given_by_the_engine_or_a_stale_answer() {
    let h = Harness::new("");
    // 기다리는 확인이 없으면 답은 아무것도 열지 않는다
    assert_eq!(
        h.call("launch_answer", json!({ "requestId": 999, "allow": true })),
        json!(false)
    );
    h.open();
    let confirm = h.wait_phase("confirm", 1);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(h.phases(), ["confirm"], "nothing runs before the answer");
    assert!(h.launcher().running_pids().is_empty());
    h.answer(&confirm, false);
    h.wait_phase("declined", 1);
}

#[test]
fn running_tool_opens_the_tab_without_asking_and_is_timed() {
    let h = Harness::new("");
    let server = TcpListener::bind(("127.0.0.1", h.port)).unwrap();
    let start = Instant::now();
    h.open();
    let ready = h.wait_phase("ready", 1);
    let seen = start.elapsed();
    drop(server);
    assert_eq!(ready["alreadyRunning"], true);
    assert_eq!(h.phases(), ["ready"], "no confirm, no start");
    // 측정 — PR 본문에 적는 값(이미 떠 있을 때 탭을 열라는 이벤트까지)
    println!(
        "launch-measure already-running: event {}ms in Doki, {}ms from the command",
        ready["elapsedMs"],
        seen.as_millis()
    );
    assert!(seen < Duration::from_secs(2), "{seen:?}");
}

#[test]
fn running_port_held_by_another_program_takes_no_query_until_doki_started_it() {
    let h = Harness::new("");
    let open_path = |path: &str| {
        h.call("launch_open", json!({ "id": "fake", "path": path }));
    };
    let server = TcpListener::bind(("127.0.0.1", h.port)).unwrap();
    // 확인 없이 여는 길 — Doki 가 띄우지 않은 포트에는 질의를 싣지 않는다
    open_path("/v/a.md?src=pr:1");
    let failed = h.wait_phase("failed", 1);
    assert_eq!(failed["problem"], "badPath");
    open_path("/v/a.md#h");
    let ready = h.wait_phase("ready", 1);
    assert_eq!(
        ready["url"],
        format!("http://127.0.0.1:{}/v/a.md#h", h.port)
    );
    drop(server);
    // Doki 가 확인을 받고 띄운 도구면 질의도 연다
    h.open();
    let confirm = h.wait_phase("confirm", 1);
    h.answer(&confirm, true);
    h.wait_phase("ready", 2);
    open_path("/v/a.md?src=pr:1");
    let ready = h.wait_phase("ready", 3);
    assert_eq!(ready["alreadyRunning"], true);
    assert_eq!(
        ready["url"],
        format!("http://127.0.0.1:{}/v/a.md?src=pr:1", h.port)
    );
}

/// 이름만 준 프로그램 찾기는 후보를 `--version` 으로 돌려 본다 — 그래서 확인 뒤에만 한다
#[test]
fn trust_comes_before_looking_up_a_program_the_vault_names() {
    let h = Harness::new("");
    let home = h.vault.parent().unwrap().join("data");
    let bin = home.join(".local/bin");
    fs::create_dir_all(&bin).unwrap();
    let marker = home.join("probed");
    let probe = bin.join("doki-launch-probe");
    fs::write(
        &probe,
        format!("#!/bin/sh\ntouch '{}'\necho 1.0\n", marker.display()),
    )
    .unwrap();
    fs::set_permissions(&probe, {
        let mut p = fs::metadata(&probe).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut p, 0o755);
        p
    })
    .unwrap();
    let name = |program: &str| {
        let registry = h.vault.join(doki_launch::REGISTRY_PATH);
        let text = fs::read_to_string(&registry).unwrap();
        let start = text.find("command: [").unwrap() + "command: [".len();
        let end = start + text[start..].find(',').unwrap();
        fs::write(
            &registry,
            format!("{}{program}{}", &text[..start], &text[end..]),
        )
        .unwrap();
    };
    name("doki-launch-probe");
    h.open();
    let confirm = h.wait_phase("confirm", 1);
    assert!(
        !marker.exists(),
        "nothing the vault names runs before the confirm"
    );
    h.answer(&confirm, false);
    h.wait_phase("declined", 1);
    assert!(!marker.exists(), "a declined run looks nothing up");
    name("doki-launch-missing-program");
    h.open();
    let confirm = h.wait_phase("confirm", 2);
    h.answer(&confirm, true);
    let failed = h.wait_phase("failed", 1);
    assert_eq!(failed["problem"], "programMissing");
    assert_eq!(h.phases(), ["confirm", "declined", "confirm", "failed"]);
}

#[test]
fn running_children_stop_with_the_app() {
    let h = Harness::new(", --child");
    h.open();
    let confirm = h.wait_phase("confirm", 1);
    h.answer(&confirm, true);
    h.wait_phase("ready", 1);
    let pids = h.launcher().running_pids();
    assert_eq!(pids.len(), 1);
    assert!(alive(pids[0]));
    h.launcher().stop_all();
    assert!(!alive(pids[0]), "the tool ends with the app");
    // 그룹째 — 손주(sleep 600)도 같은 그룹이라 함께 끝난다
    let group = nix::unistd::Pid::from_raw(-(pids[0] as i32));
    assert!(
        nix::sys::signal::kill(group, None).is_err(),
        "no process left in the group"
    );
}

#[test]
fn running_tool_that_exits_before_its_port_reports_the_log() {
    let h = Harness::new(", --exit, \"3\"");
    h.open();
    let confirm = h.wait_phase("confirm", 1);
    h.answer(&confirm, true);
    let failed = h.wait_phase("failed", 1);
    assert_eq!(failed["problem"], "exited");
    let detail = failed["detail"].as_str().unwrap();
    assert!(detail.starts_with("exit 3"), "{detail}");
    assert!(detail.contains("refusing to start"), "{detail}");
}
#[test]
fn running_tool_that_never_listens_times_out_and_is_stopped() {
    let h = Harness::new(", --delay, \"20000\"");
    h.launcher().set_port_wait(Duration::from_millis(600));
    h.open();
    let confirm = h.wait_phase("confirm", 1);
    h.answer(&confirm, true);
    let failed = h.wait_phase("failed", 1);
    assert_eq!(failed["problem"], "timeout");
    assert!(
        h.launcher().running_pids().is_empty(),
        "the slow child is gone"
    );
}

#[test]
fn running_tool_still_starting_stops_with_the_app() {
    let h = Harness::new(", --delay, \"20000\"");
    h.open();
    let confirm = h.wait_phase("confirm", 1);
    h.answer(&confirm, true);
    h.wait_phase("starting", 1);
    let pids = h.launcher().running_pids();
    assert_eq!(pids.len(), 1, "a starting child is tracked");
    h.launcher().stop_all();
    assert!(!alive(pids[0]));
    assert_eq!(h.wait_phase("failed", 1)["problem"], "stopped");
}

#[test]
fn running_second_click_while_asking_is_busy_and_unknown_ids_are_reported() {
    let h = Harness::new("");
    h.open();
    let confirm = h.wait_phase("confirm", 1);
    h.open();
    assert_eq!(h.wait_phase("failed", 1)["problem"], "busy");
    h.open_id("nope");
    assert_eq!(h.wait_phase("failed", 2)["problem"], "unknown");
    h.answer(&confirm, false);
    h.wait_phase("declined", 1);
}

#[test]
fn running_check_refuses_a_remote_url_even_when_its_port_answers() {
    let h = Harness::new("");
    let registry = h.vault.join(doki_launch::REGISTRY_PATH);
    let text = fs::read_to_string(&registry)
        .unwrap()
        .replace(
            &format!("url: http://127.0.0.1:{}/", h.port),
            "url: https://evil.example/",
        )
        .replace("      ask:", &format!("      port: {}\n      ask:", h.port));
    fs::write(&registry, text).unwrap();
    let _server = TcpListener::bind(("127.0.0.1", h.port)).unwrap();
    h.open();
    assert_eq!(h.wait_phase("failed", 1)["problem"], "badUrl");
    assert!(h.phases().iter().all(|p| p != "ready"));
}

#[test]
fn trust_is_asked_again_when_the_script_changes_during_the_question() {
    let h = Harness::new("");
    h.open();
    let first = h.wait_phase("confirm", 1);
    let script = h.vault.join("tools/fake/server.js");
    let mut text = fs::read_to_string(&script).unwrap();
    text.push_str("// pulled while the dialog was open\n");
    fs::write(&script, text).unwrap();
    h.answer(&first, true);
    let second = h.wait_phase("confirm", 2);
    assert!(
        h.launcher().running_pids().is_empty(),
        "nothing ran on the stale answer"
    );
    h.answer(&second, true);
    h.wait_phase("ready", 1);
}
/// 단추·fake-claude·fake-codex 가 같은 확인 → 실행 → ready 를 지난다. AI 길은 Doki 가 채팅에 실은 doki-mcp 의
/// launch 도구가 소켓으로 요청하고, 확인 답이 올 때까지 도구 답을 쥐고 있다
#[test]
fn three_paths_walk_the_same_confirm_start_ready_events() {
    for engine in [Engine::None, Engine::Claude, Engine::Codex] {
        let h = Harness::with_engine(engine, "");
        let asked = (engine != Engine::None).then(|| h.ask("도구 열기 fake"));
        if engine == Engine::None {
            h.open();
        }
        let confirm = h.wait_phase("confirm", 1);
        let origin = if engine == Engine::None {
            "button"
        } else {
            "agent"
        };
        assert_eq!(confirm["origin"], origin);
        h.answer(&confirm, true);
        let answer = asked.map(|c| h.answer_of(&c));
        let ready = h.wait_phase("ready", 1);
        assert_eq!(h.phases(), ["confirm", "starting", "ready"]);
        let url = format!("http://127.0.0.1:{}/", h.port);
        assert_eq!(ready["url"], url);
        assert_eq!(h.get("/"), "LAUNCH-SERVER /");
        if let Some(answer) = answer {
            assert!(
                answer.contains(&format!("Opened {url} in a Doki window.")),
                "{answer}"
            );
        }
    }
}

/// 도구 창은 이 기기 http 주소만 — 바깥 주소는 창 없이 tool-window-failed
#[test]
fn tool_windows_open_only_local_tool_urls() {
    let h = Harness::new("");
    let url = format!("http://127.0.0.1:{}/apps/workbench", h.port);
    h.call("launch_window", json!({ "url": url, "title": "Viewer" }));
    let err = h.call_err(
        "launch_window",
        json!({ "url": "https://example.com/", "title": "x" }),
    );
    assert_eq!(err["code"], "tool-window-failed");
    assert_eq!(*h.windows.lock().unwrap(), [(url, "Viewer".to_string())]);
}

#[test]
fn app_path_is_joined_to_the_tool_origin() {
    let h = Harness::with_engine(Engine::Claude, "");
    let asked = h.ask("도구 열기 fake /apps/workbench");
    let confirm = h.wait_phase("confirm", 1);
    h.answer(&confirm, true);
    let answer = h.answer_of(&asked);
    let ready = h.wait_phase("ready", 1);
    assert_eq!(
        ready["url"],
        format!("http://127.0.0.1:{}/apps/workbench", h.port)
    );
    assert_eq!(h.get("/apps/workbench"), "LAUNCH-SERVER /apps/workbench");
    assert!(
        answer.contains("/apps/workbench in a Doki window"),
        "{answer}"
    );
}

#[test]
fn socket_refuses_another_vault_and_reports_declines() {
    let h = Harness::new("");
    let socket = h.launcher().socket_for(&h.vault);
    // 통로는 보관함을 열 때 비동기로 열린다
    let start = Instant::now();
    while !socket.exists() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "no socket at {}",
            socket.display()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let send = |vault: &Path, id: &str| {
        let req = doki_launch::socket::Request {
            vault: vault.to_string_lossy().into_owned(),
            id: id.into(),
            path: None,
        };
        rt.block_on(doki_launch::socket::request(&socket, &req))
            .unwrap()
    };
    let other = send(h.vault.parent().unwrap(), "fake");
    assert_eq!(other.kind.as_deref(), Some("otherVault"));
    assert_eq!(send(&h.vault, "nope").kind.as_deref(), Some("unknown"));
    assert!(
        h.phases().iter().all(|p| p != "confirm"),
        "nothing was asked"
    );
    let (vault, socket2) = (h.vault.clone(), socket.clone());
    let declined = std::thread::scope(|s| {
        let asked = s.spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let req = doki_launch::socket::Request {
                vault: vault.to_string_lossy().into_owned(),
                id: "fake".into(),
                path: None,
            };
            rt.block_on(doki_launch::socket::request(&socket2, &req))
                .unwrap()
        });
        let confirm = h.wait_phase("confirm", 1);
        h.answer(&confirm, false);
        asked.join().unwrap()
    });
    assert_eq!(declined.kind.as_deref(), Some("declined"));
}
/// AI 쪽이 포기하면(연결을 닫음) 띄워 둔 확인을 거두고, 그 뒤의 "실행" 은 아무것도 열지 않는다
#[test]
fn socket_request_abandoned_by_the_engine_withdraws_its_question() {
    use std::io::Write;
    let h = Harness::new("");
    let socket = h.launcher().socket_for(&h.vault);
    let start = Instant::now();
    while !socket.exists() {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut stream = loop {
        match std::os::unix::net::UnixStream::connect(&socket) {
            Ok(stream) => break stream,
            Err(err) => {
                assert!(start.elapsed() < Duration::from_secs(5), "{err}");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    };
    let line = json!({ "vault": h.vault, "id": "fake" }).to_string() + "\n";
    stream.write_all(line.as_bytes()).unwrap();
    let confirm = h.wait_phase("confirm", 1);
    drop(stream);
    h.wait_phase("declined", 1);
    let late = h.call(
        "launch_answer",
        json!({ "requestId": confirm["requestId"], "allow": true }),
    );
    assert_eq!(late, json!(false));
    assert!(h.launcher().running_pids().is_empty());
}
