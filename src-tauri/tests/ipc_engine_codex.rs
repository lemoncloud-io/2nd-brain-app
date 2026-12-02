//! Codex 엔진 — 상태(로그인 판정)를 명령으로 불러 보고, 원샷 엔진 팩토리가 용도마다 맞는 sandbox·모델·MCP 로 가짜 codex 를 돌려
//! Claude 와 같은 EngineEvent 순서와 실패 분류를 내는지(AC-17). 가짜 CLI 가 sh 스크립트라 unix 에서만 돈다.
//! ui-hangul-ignore: 테스트 주석
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};

use doki_cli::EngineKind;
use doki_cli::resolve::Env;
use doki_engine::oneshot::Job;
use doki_engine::{EngineEvent, FailReason};
use doki_lib::engine::{EngineCli, EngineRun, create_engine, engine_cli_of, engine_status};
use doki_lib::{AppInfo, AppState, ErrorCode, specta_builder};
use doki_settings::SettingsStore;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Manager, WebviewWindow, WebviewWindowBuilder};

fn fake(name: &str) -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../test/fixtures/fake-codex")
        .join(name)
        .join("codex")
        .to_string_lossy()
        .into_owned()
}

struct Harness {
    app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    _home: tempfile::TempDir,
}

impl Harness {
    /// 홈·PATH 를 비운 환경 — 사용자 PC 의 진짜 codex 를 찾지 않게
    fn new(settings: Value, extra: &[(&str, &str)]) -> Self {
        let home = tempfile::tempdir().unwrap();
        let data = home.path().join("data");
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join("settings.json"), settings.to_string()).unwrap();
        let mut env: Env = [
            (
                "HOME".to_string(),
                home.path().to_string_lossy().into_owned(),
            ),
            ("PATH".to_string(), "/usr/bin:/bin".to_string()),
        ]
        .into_iter()
        .collect();
        for (k, v) in extra {
            env.insert((*k).to_string(), (*v).to_string());
        }
        let state = AppState::new(SettingsStore::new(&data), AppInfo::current("0"), |_, _| {})
            .with_base_env(env);
        let app = mock_builder()
            .manage(state)
            .invoke_handler(specta_builder::<MockRuntime>().invoke_handler())
            .build(mock_context(noop_assets()))
            .expect("mock app");
        let window = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("main window");
        Self {
            app,
            window,
            _home: home,
        }
    }

    fn status(&self) -> Value {
        get_ipc_response(
            &self.window,
            InvokeRequest {
                cmd: "engine_get_status".into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: doki_lib::nav::APP_ORIGIN.parse().unwrap(),
                body: InvokeBody::Json(json!({})),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
        .map(|body| body.deserialize::<Value>().unwrap())
        .unwrap()
    }

    fn state(&self) -> tauri::State<'_, AppState> {
        self.app.state::<AppState>()
    }

    fn engine(&self, name: &str, run: EngineRun) -> doki_engine::oneshot::OneShot {
        let cli = EngineCli {
            kind: EngineKind::Codex,
            path: fake(name).into(),
        };
        create_engine(&self.state(), run, &cli)
    }

    fn args(&self, run: EngineRun) -> Vec<String> {
        (self.engine("args", run).spec().args)(Path::new("/vault"))
    }

    fn run(&self, name: &str, run: EngineRun, vault: &Path) -> Vec<EngineEvent> {
        let engine = self.engine(name, run);
        let job = Job {
            vault_dir: vault.to_path_buf(),
            prompt: "p".into(),
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut events = Vec::new();
        rt.block_on(engine.run(&job, &mut |e| events.push(e)));
        events
    }
}

/// 명령과 같은 함수를 직접 — 팩토리가 쓰는 Rust 모양
fn h_status(h: &Harness) -> doki_cli::EngineStatus {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(engine_status(&h.state()))
}

fn value_of(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .map(|i| args[i + 1].clone())
}

#[test]
fn codex_login_status_decides_whether_the_engine_may_run() {
    let h = Harness::new(
        json!({"engine": "codex"}),
        &[("CODEX_CLI_PATH", &fake("logged-in"))],
    );
    let status = h.status();
    assert_eq!(status["engine"], "codex");
    assert_eq!(status["cli"]["path"], fake("logged-in"));
    assert_eq!(status["auth"]["loggedIn"], true);
    assert_eq!(status["auth"]["unknown"], false);
    let status = h_status(&h);
    assert_eq!(engine_cli_of(&status).unwrap().kind, EngineKind::Codex);

    let out = Harness::new(
        json!({"engine": "codex"}),
        &[("CODEX_CLI_PATH", &fake("logged-out"))],
    );
    let status = out.status();
    assert_eq!(status["auth"]["loggedIn"], false);
    assert_eq!(status["auth"]["unknown"], false);
    let status = h_status(&out);
    let err = engine_cli_of(&status).unwrap_err();
    assert_eq!(err.code, ErrorCode::LoginNeeded);
    assert_eq!(err.detail, "Codex");

    // login status 를 모르는 판(사용법 오류로 끝남)은 로그아웃이 아니라 모름
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("codex");
    fs::write(
        &old,
        "#!/bin/sh\n[ \"$1\" = --version ] && { echo 'codex-cli 0.1.0'; exit 0; }\necho \"error: unrecognized subcommand '$1'\" >&2\nexit 2\n",
    )
    .unwrap();
    fs::set_permissions(&old, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let unknown = Harness::new(
        json!({"engine": "codex"}),
        &[("CODEX_CLI_PATH", &old.to_string_lossy())],
    );
    let s = unknown.status();
    assert_eq!(
        s["auth"],
        json!({"loggedIn": false, "email": null, "authMethod": null, "unknown": true}),
        "{s}"
    );
}

#[test]
fn each_use_gets_its_sandbox_model_and_only_the_selection_fix_gets_mcp() {
    let h = Harness::new(
        json!({"engine": "codex", "model": "gpt-5.1", "draftModel": "gpt-5.1-codex", "mcpServers": [
            {"name": "docs", "enabled": true, "kind": "http", "url": "https://d.example/mcp"}
        ]}),
        &[],
    );
    let ingest = h.args(EngineRun::Ingest);
    assert_eq!(value_of(&ingest, "-s").as_deref(), Some("workspace-write"));
    assert_eq!(
        value_of(&ingest, "--add-dir").as_deref(),
        Some("/vault/.git")
    );
    assert_eq!(value_of(&ingest, "-C").as_deref(), Some("/vault"));
    for run in [EngineRun::Lint, EngineRun::Draft, EngineRun::Aside] {
        let args = h.args(run);
        assert_eq!(
            value_of(&args, "-s").as_deref(),
            Some("read-only"),
            "{run:?}"
        );
        assert!(!args.contains(&"--add-dir".to_string()), "{run:?}");
    }
    assert_eq!(
        value_of(&h.args(EngineRun::Draft), "-m").as_deref(),
        Some("gpt-5.1-codex")
    );
    for run in [EngineRun::Ingest, EngineRun::Lint, EngineRun::Aside] {
        assert_eq!(
            value_of(&h.args(run), "-m").as_deref(),
            Some("gpt-5.1"),
            "{run:?}"
        );
    }
    let mcp = r#"mcp_servers.docs.url="https://d.example/mcp""#.to_string();
    assert!(h.args(EngineRun::Aside).contains(&mcp));
    for run in [EngineRun::Ingest, EngineRun::Lint, EngineRun::Draft] {
        assert!(!h.args(run).contains(&mcp), "{run:?}");
    }
    for run in [
        EngineRun::Ingest,
        EngineRun::Lint,
        EngineRun::Draft,
        EngineRun::Aside,
    ] {
        let args = h.args(run);
        assert_eq!(args.last().map(String::as_str), Some("-"));
        assert!(args.contains(&"web_search=\"disabled\"".to_string()));
    }
}

#[test]
fn oneshot_runs_from_the_factory_emit_the_claude_event_order_and_failure_kinds() {
    let h = Harness::new(json!({"engine": "codex"}), &[]);
    let vault = tempfile::tempdir().unwrap();
    // 위키 초안(읽기 전용) — 세션 → 도구 → 글 → 성공, Claude 와 같은 순서
    let draft = h.run("run", EngineRun::Draft, vault.path());
    assert!(matches!(draft[0], EngineEvent::Session { .. }));
    assert!(matches!(draft[1], EngineEvent::Tool { ref name, .. } if name == "command"));
    assert_eq!(
        draft[2..],
        [
            EngineEvent::Text {
                text: "hello vault".into()
            },
            EngineEvent::Done {
                ok: true,
                canceled: false
            }
        ]
    );
    // 점검 — 턴 실패는 안쪽 오류 문구 하나와 실패 done
    let lint = h.run("fail", EngineRun::Lint, vault.path());
    assert_eq!(
        lint[1..],
        [
            EngineEvent::Fail {
                reason: FailReason::Engine,
                detail: "The 'no-such-model-xyz' model is not supported when using Codex with a ChatGPT account.".into()
            },
            EngineEvent::Done {
                ok: false,
                canceled: false
            }
        ]
    );
    // 위키화 — 파일 바뀜을 알리고 lock 은 풀어 둔다
    let ingest = h.run("write", EngineRun::Ingest, vault.path());
    assert!(
        ingest
            .iter()
            .any(|e| matches!(e, EngineEvent::FileChange { .. }))
    );
    assert_eq!(
        ingest.last(),
        Some(&EngineEvent::Done {
            ok: true,
            canceled: false
        })
    );
    assert!(!vault.path().join(".locks/vault-ingest.lock").exists());
}
