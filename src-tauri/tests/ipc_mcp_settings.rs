//! MCP 서버 설정 명령을 이름·인자로 불러 본다(AC-46) — 저장·읽기 왕복(정규화·비밀 가리기), 연결 시험의 성공·실패 종류,
//! 응답 없는 서버가 시간 제한 안에 끝나고 띄운 프로세스가 남지 않는지.
//! ui-hangul-ignore: 테스트
#![cfg(unix)]

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;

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
    tmp: tempfile::TempDir,
}

impl Harness {
    /// 시험 시간 제한은 짧게 — 응답 없는 서버 시험이 오래 걸리지 않게
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let state = AppState::new(
            SettingsStore::new(tmp.path().join("data")),
            AppInfo::current("0"),
            |_, _| {},
        )
        .with_mcp_probe_timeout(Duration::from_millis(500));
        let app = mock_builder()
            .manage(state)
            .invoke_handler(specta_builder::<MockRuntime>().invoke_handler())
            .build(mock_context(noop_assets()))
            .expect("mock app");
        let window = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("main window");
        Self {
            _app: app,
            window,
            tmp,
        }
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

    fn save(&self, servers: Value) -> Value {
        self.call(
            "mcp_set_servers",
            json!({ "serversJson": servers.to_string() }),
        )
    }

    fn probe(&self, name: &str) -> Value {
        self.call("mcp_probe_server", json!({ "name": name }))
    }

    /// 실행 파일 스크립트를 쓰고 stdio 서버 항목으로 저장한다
    fn save_script(&self, name: &str, body: &str) -> PathBuf {
        let path = self.tmp.path().join(format!("{name}.sh"));
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        self.save(json!([{ "name": name, "kind": "stdio", "command": path }]));
        path
    }
}

fn alive(pid: i32) -> bool {
    nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_ok()
}

#[test]
fn servers_round_trip_normalized_and_secrets_are_hidden() {
    let h = Harness::new();
    assert_eq!(h.call("mcp_get_servers", json!({})), json!([]));

    let saved = h.save(json!([
        {
            "name": " files ",
            "kind": "stdio",
            "command": "npx",
            "args": ["-y", "pkg", 3],
            "env": { "API_TOKEN": "tok-secret-value-1234567", "bad key": "x" }
        },
        { "name": "files", "kind": "stdio", "command": "dup" },
        { "name": "has space", "kind": "stdio", "command": "x" },
        { "name": "web", "enabled": false, "kind": "http", "url": "https://example.com/mcp", "command": "ignored" },
        { "name": "no-url", "kind": "http", "url": "ftp://x" },
        "junk"
    ]));
    let want = json!([
        {
            "name": "files", "enabled": true, "kind": "stdio", "command": "npx",
            "args": ["-y", "pkg"], "env": { "API_TOKEN": "tok-secret-value-1234567" }, "url": ""
        },
        {
            "name": "web", "enabled": false, "kind": "http", "command": "",
            "args": [], "env": {}, "url": "https://example.com/mcp"
        }
    ]);
    assert_eq!(saved, want);
    assert_eq!(h.call("mcp_get_servers", json!({})), want);

    // 설정 키는 옛 판 그대로 mcpServers
    let file: Value =
        serde_json::from_str(&fs::read_to_string(h.tmp.path().join("data/settings.json")).unwrap())
            .unwrap();
    assert_eq!(file["mcpServers"][0]["name"], "files");
    // 저장한 비밀은 진단 기록에서 가려진다
    let shown = doki_diagnostics::redact("auth tok-secret-value-1234567 end", None);
    assert!(!shown.contains("tok-secret-value-1234567"), "{shown}");

    // 읽지 못하는 글은 저장하지 않는다 — 있던 서버가 그대로 남는다
    assert_eq!(
        h.call("mcp_set_servers", json!({ "serversJson": "[{broken" })),
        want
    );
    assert_eq!(h.call("mcp_get_servers", json!({})), want);

    // 모양이 틀린 입력은 빈 목록으로 저장된다
    assert_eq!(h.save(json!("nope")), json!([]));
    assert_eq!(h.call("mcp_get_servers", json!({})), json!([]));
}

#[test]
fn probing_an_unsaved_or_empty_name_is_refused() {
    let h = Harness::new();
    assert_eq!(h.probe(""), json!({ "status": "no-name" }));
    assert_eq!(h.probe("ghost"), json!({ "status": "not-saved" }));
}

#[test]
fn a_stdio_server_that_answers_initialize_passes() {
    let h = Harness::new();
    h.save_script(
        "fake",
        r#"read line
printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2024-11-05"}}'
sleep 5"#,
    );
    assert_eq!(h.probe("fake"), json!({ "status": "ok" }));
}

#[test]
fn a_silent_server_times_out_and_is_not_left_running() {
    let h = Harness::new();
    let pid_file = h.tmp.path().join("pid");
    h.save_script(
        "silent",
        &format!("echo $$ > '{}'\nexec sleep 30", pid_file.display()),
    );
    let started = std::time::Instant::now();
    assert_eq!(
        h.probe("silent"),
        json!({ "status": "failed", "reason": { "kind": "command-timeout" } })
    );
    assert!(started.elapsed() < Duration::from_secs(5));
    let pid: i32 = fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(!alive(pid), "probe left pid {pid} running");
}

#[test]
fn stdio_failures_have_their_own_kinds() {
    let h = Harness::new();
    h.save_script("gone", "exit 0");
    assert_eq!(
        h.probe("gone"),
        json!({ "status": "failed", "reason": { "kind": "exited" } })
    );
    h.save_script(
        "noisy",
        "read line\nhead -c 200000 /dev/zero | tr '\\0' 'x'",
    );
    assert_eq!(
        h.probe("noisy"),
        json!({ "status": "failed", "reason": { "kind": "bad-reply" } })
    );
    h.save(json!([{ "name": "nope", "kind": "stdio", "command": "/no/such/doki-binary" }]));
    assert_eq!(
        h.probe("nope"),
        json!({ "status": "failed", "reason": { "kind": "spawn-failed" } })
    );
}

/// 한 번 응답하고 끝나는 가짜 http 서버 — 주소를 돌려준다
fn serve_once(status_line: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let _ = write!(
                stream,
                "{status_line}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
            );
        }
    });
    format!("http://{addr}/mcp")
}

#[test]
fn an_http_server_passes_when_reached_even_if_it_refuses() {
    let h = Harness::new();
    let url = serve_once("HTTP/1.1 405 Method Not Allowed");
    h.save(json!([{ "name": "web", "kind": "http", "url": url }]));
    assert_eq!(h.probe("web"), json!({ "status": "ok" }));
}

#[test]
fn an_unreachable_http_server_fails() {
    let h = Harness::new();
    // 닫힌 포트 — 바인드 뒤 바로 놓는다
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    h.save(json!([{ "name": "web", "kind": "http", "url": format!("http://127.0.0.1:{port}/") }]));
    assert_eq!(
        h.probe("web"),
        json!({ "status": "failed", "reason": { "kind": "unreachable" } })
    );
}
