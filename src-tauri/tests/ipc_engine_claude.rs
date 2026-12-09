//! 엔진 CLI 명령을 이름·인자로 불러 본다 — 상태·설정·로그인·로그아웃·설치·사용량, 그리고 원샷 엔진 팩토리가
//! 용도마다 맞는 프로필로 가짜 claude 를 돌려 기존 EngineEvent 순서와 실패 분류를 내는지(AC-16).
//! 가짜 CLI 가 sh 스크립트라 unix 에서만 돈다. ui-hangul-ignore: 테스트 주석
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use doki_cli::resolve::Env;
use doki_cli::usage::{Token, UsageSource};
use doki_cli::{AuthState, CliInfo, EngineKind, EngineStatus, MissingKind};
use doki_engine::oneshot::Job;
use doki_engine::{EngineEvent, FailReason};
use doki_lib::engine::{EngineCli, EngineRun, create_engine, engine_cli_of};
use doki_lib::{AppInfo, AppState, ErrorCode, specta_builder};
use doki_settings::SettingsStore;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Manager, WebviewWindow, WebviewWindowBuilder};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test/fixtures")
}

fn fake(name: &str) -> String {
    fixtures()
        .join("fake-claude")
        .join(name)
        .join("claude")
        .to_string_lossy()
        .into_owned()
}

type Events = Arc<Mutex<Vec<(String, Value)>>>;

struct Harness {
    app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    events: Events,
    _home: tempfile::TempDir,
    home: PathBuf,
    data: PathBuf,
}

struct FakeUsage;

impl UsageSource for FakeUsage {
    fn read_token(&self) -> Option<Token> {
        Some(Token::new("sk-secret-42".into()))
    }

    fn ask(&self, _token: &Token) -> Result<(u16, Value), String> {
        Ok((
            200,
            json!({"five_hour": {"utilization": 12.6, "resets_at": "2026-11-30T15:00:00Z"}}),
        ))
    }
}

impl Harness {
    /// 홈·PATH 를 비운 환경 — 사용자 PC 의 진짜 claude 를 찾지 않게
    fn new(settings: Value, extra: &[(&str, &str)]) -> Self {
        let home_dir = tempfile::tempdir().unwrap();
        let home = home_dir.path().to_path_buf();
        let data = home.join("data");
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join("settings.json"), settings.to_string()).unwrap();
        let mut env: Env = [
            ("HOME".to_string(), home.to_string_lossy().into_owned()),
            ("PATH".to_string(), "/usr/bin:/bin".to_string()),
        ]
        .into_iter()
        .collect();
        for (k, v) in extra {
            env.insert((*k).to_string(), (*v).to_string());
        }
        let events: Events = Arc::default();
        let sink = Arc::clone(&events);
        let state = AppState::new(
            SettingsStore::new(&data),
            AppInfo::current("0"),
            move |e, p| {
                sink.lock().unwrap().push((e.to_string(), p));
            },
        )
        .with_base_env(env)
        .with_usage_source(Arc::new(FakeUsage));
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
            events,
            _home: home_dir,
            home,
            data,
        }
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

    fn state(&self) -> tauri::State<'_, AppState> {
        self.app.state::<AppState>()
    }

    fn settings(&self) -> Value {
        serde_json::from_str(&fs::read_to_string(self.data.join("settings.json")).unwrap()).unwrap()
    }
}

#[test]
fn status_reads_the_installed_cli_and_its_login() {
    let h = Harness::new(json!({"claudePath": fake("logged-in")}), &[]);
    assert_eq!(
        h.call("engine_get_status", json!({})).unwrap(),
        json!({
            "engine": "claude",
            "cli": {"path": fake("logged-in"), "version": "2.1.0 (Claude Code)"},
            "auth": {"loggedIn": true, "email": "user@example.com", "authMethod": "claude.ai", "unknown": false}
        })
    );
    let out = Harness::new(json!({"claudePath": fake("logged-out")}), &[]);
    assert_eq!(
        out.call("engine_get_status", json!({})).unwrap()["auth"]["loggedIn"],
        false
    );
    // 상태를 못 읽은 것은 로그아웃이 아니라 "모름"
    let unknown = Harness::new(json!({"claudePath": fake("ok")}), &[]);
    let auth = &unknown.call("engine_get_status", json!({})).unwrap()["auth"];
    assert_eq!(auth["loggedIn"], false);
    assert_eq!(auth["unknown"], true);
    // 환경 변수 CLAUDE_CLI_PATH 도 본다
    let by_env = Harness::new(json!({}), &[("CLAUDE_CLI_PATH", &fake("logged-in"))]);
    assert_eq!(
        by_env.call("engine_get_status", json!({})).unwrap()["auth"]["loggedIn"],
        true
    );
}

#[test]
fn a_missing_cli_is_reported_and_login_and_logout_refuse_with_its_code() {
    let h = Harness::new(json!({}), &[]);
    assert_eq!(
        h.call("engine_get_status", json!({})).unwrap()["cli"],
        json!({"missing": true, "kind": "not-installed", "label": "Claude", "detail": ""})
    );
    for cmd in ["engine_start_login", "engine_logout"] {
        let err = h.call(cmd, json!({})).unwrap_err();
        assert_eq!(err["code"], "cli-not-installed", "{cmd}");
        assert_eq!(err["detail"], "Claude");
    }
}

#[test]
fn login_remembers_the_cli_and_logout_returns_the_new_status() {
    let h = Harness::new(json!({}), &[("CLAUDE_CLI_PATH", &fake("logged-in"))]);
    h.call("engine_start_login", json!({})).unwrap();
    assert_eq!(h.settings()["claudePath"], fake("logged-in"));
    let after = h.call("engine_logout", json!({})).unwrap();
    assert_eq!(after["cli"]["path"], fake("logged-in"));
    // logged-out 가짜의 logout 은 실패 — 원문을 들고 온다
    let out = Harness::new(json!({"claudePath": fake("logged-out")}), &[]);
    let err = out.call("engine_logout", json!({})).unwrap_err();
    assert_eq!(err["code"], "logout-failed");
}

#[test]
fn codex_status_uses_its_own_cli_and_login_status() {
    let codex = fixtures()
        .join("fake-codex/logged-in/codex")
        .to_string_lossy()
        .into_owned();
    let h = Harness::new(json!({"engine": "codex"}), &[("CODEX_CLI_PATH", &codex)]);
    let status = h.call("engine_get_status", json!({})).unwrap();
    assert_eq!(status["engine"], "codex");
    assert_eq!(status["cli"]["version"], "codex-cli 0.154.0");
    assert_eq!(status["auth"]["authMethod"], "ChatGPT");
}

#[test]
fn engine_settings_are_normalized_saved_and_read_back() {
    let h = Harness::new(json!({"models": {"chat": "opus"}, "keep": 1}), &[]);
    assert_eq!(
        h.call("engine_get_settings", json!({})).unwrap(),
        json!({"engine": "claude", "model": "opus", "draftModel": null, "effort": null})
    );
    let saved = h
        .call(
            "engine_set_settings",
            json!({"settings": {"engine": "claude", "model": "sonnet", "draftModel": "-bad", "effort": "max"}}),
        )
        .unwrap();
    assert_eq!(
        saved,
        json!({"engine": "claude", "model": "sonnet", "draftModel": null, "effort": "max"})
    );
    assert_eq!(
        h.settings(),
        json!({"engine": "claude", "model": "sonnet", "effort": "max", "keep": 1})
    );
    // 다른 엔진의 단계는 저장하지 않는다
    let codex = h
        .call(
            "engine_set_settings",
            json!({"settings": {"engine": "codex", "effort": "max"}}),
        )
        .unwrap();
    assert_eq!(codex["effort"], serde_json::Value::Null);
}

#[test]
fn install_runs_the_installer_reports_lines_and_finds_the_cli() {
    let installer = fixtures()
        .join("fake-installer/ok")
        .to_string_lossy()
        .into_owned();
    let h = Harness::new(json!({}), &[("DOKI_INSTALL_CMD_CLAUDE", &installer)]);
    assert_eq!(
        h.call("engine_install", json!({})).unwrap(),
        json!({"ok": true, "version": "2.1.0 (Claude Code)", "reason": null, "detail": ""})
    );
    assert!(h.data.join("installed-cli/claude").exists());
    let lines: Vec<Value> = h
        .events
        .lock()
        .unwrap()
        .iter()
        .filter(|(e, _)| e == "engine:install-event")
        .map(|(_, p)| p.clone())
        .collect();
    assert_eq!(lines.last(), Some(&json!("Installation complete")));
    // 설치한 CLI 는 다음 상태에서 공식 설치 위치로 찾힌다
    let status = h.call("engine_get_status", json!({})).unwrap();
    assert_eq!(
        status["cli"]["path"],
        h.home.join(".local/bin/claude").to_string_lossy().as_ref()
    );
}

#[test]
fn account_usage_carries_numbers_and_never_the_token() {
    let h = Harness::new(json!({}), &[]);
    let usage = h.call("usage_get_account", json!({"fresh": true})).unwrap();
    assert_eq!(usage["fiveHour"], 13);
    assert_eq!(usage["fiveHourResetsAt"], "2026-11-30T15:00:00Z");
    assert!(!usage.to_string().contains("sk-secret-42"));
    assert_eq!(h.call("usage_get_account", json!({})).unwrap(), usage);
}

fn status(cli: CliInfo, logged_in: bool) -> EngineStatus {
    EngineStatus {
        engine: EngineKind::Claude,
        cli,
        auth: AuthState {
            logged_in,
            ..AuthState::default()
        },
    }
}

#[test]
fn the_engine_cli_is_the_logged_in_one_or_a_coded_reason() {
    let found = CliInfo::Found {
        path: "/x/claude".into(),
        version: "1".into(),
    };
    assert_eq!(
        engine_cli_of(&status(found.clone(), true)).unwrap(),
        EngineCli {
            kind: EngineKind::Claude,
            path: "/x/claude".into()
        }
    );
    let err = engine_cli_of(&status(found, false)).unwrap_err();
    assert_eq!(
        (err.code, err.detail.as_str()),
        (ErrorCode::LoginNeeded, "Claude")
    );
    let spawn = CliInfo::Missing {
        missing: true,
        kind: MissingKind::SpawnFailed,
        label: "Claude".into(),
        detail: "/x/claude: Permission denied".into(),
    };
    let err = engine_cli_of(&status(spawn, false)).unwrap_err();
    assert_eq!(err.code, ErrorCode::CliSpawnFailed);
    assert_eq!(err.detail, "Claude\n/x/claude: Permission denied");
}

fn args_of(h: &Harness, run: EngineRun) -> Vec<String> {
    let cli = EngineCli {
        kind: EngineKind::Claude,
        path: fake("args").into(),
    };
    (create_engine(&h.state(), run, &cli).spec().args)(Path::new("/vault"))
}

fn value_of(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .map(|i| args[i + 1].clone())
}

const ALL: [EngineRun; 4] = [
    EngineRun::Ingest,
    EngineRun::Lint,
    EngineRun::Draft,
    EngineRun::Aside,
];

#[test]
fn each_use_gets_its_profile_and_only_the_selection_fix_gets_mcp() {
    let h = Harness::new(
        json!({"mcpServers": [
            {"name": "docs", "enabled": true, "kind": "http", "url": "https://d.example/mcp"},
            {"name": "off", "enabled": false, "kind": "stdio", "command": "x"}
        ]}),
        &[],
    );
    let aside = args_of(&h, EngineRun::Aside);
    assert_eq!(
        value_of(&aside, "--allowedTools").as_deref(),
        Some("Read,Glob,Grep,mcp__docs__*")
    );
    let config: Value = serde_json::from_str(&value_of(&aside, "--mcp-config").unwrap()).unwrap();
    assert_eq!(
        config,
        json!({"mcpServers": {"docs": {"type": "http", "url": "https://d.example/mcp"}}})
    );
    for run in [EngineRun::Ingest, EngineRun::Lint, EngineRun::Draft] {
        assert!(
            !args_of(&h, run).contains(&"--mcp-config".to_string()),
            "{run:?}"
        );
    }
    let plain = Harness::new(json!({}), &[]);
    for run in [EngineRun::Lint, EngineRun::Draft, EngineRun::Aside] {
        assert_eq!(
            value_of(&args_of(&plain, run), "--allowedTools").as_deref(),
            Some("Read,Glob,Grep")
        );
    }
    let ingest = args_of(&plain, EngineRun::Ingest);
    assert_eq!(
        value_of(&ingest, "--allowedTools").as_deref(),
        Some("Read,Write,Edit,Glob,Grep,Bash(git:*)")
    );
    assert_eq!(
        value_of(&ingest, "--permission-mode").as_deref(),
        Some("acceptEdits")
    );
    for run in ALL {
        let args = args_of(&plain, run);
        assert!(!args.join(" ").contains("WebFetch") && !args.join(" ").contains("WebSearch"));
        assert_eq!(
            value_of(&args, "--setting-sources").as_deref(),
            Some("project")
        );
        assert!(!args.iter().any(|a| a.contains("permission-prompt-tool")));
    }
}

#[test]
fn one_model_serves_every_use_and_only_the_draft_takes_the_draft_model() {
    let h = Harness::new(json!({"model": "sonnet", "draftModel": "haiku"}), &[]);
    assert_eq!(
        value_of(&args_of(&h, EngineRun::Draft), "--model").as_deref(),
        Some("haiku")
    );
    for run in [EngineRun::Ingest, EngineRun::Lint, EngineRun::Aside] {
        assert_eq!(
            value_of(&args_of(&h, run), "--model").as_deref(),
            Some("sonnet")
        );
    }
    let none = Harness::new(json!({"model": "-x"}), &[]);
    assert!(!args_of(&none, EngineRun::Ingest).contains(&"--model".to_string()));
    let legacy = Harness::new(json!({"models": {"chat": "opus"}}), &[]);
    assert_eq!(
        value_of(&args_of(&legacy, EngineRun::Draft), "--model").as_deref(),
        Some("opus")
    );
    // 만들 때마다 설정을 다시 읽는다
    h.call(
        "engine_set_settings",
        json!({"settings": {"engine": "claude", "model": "opus"}}),
    )
    .unwrap();
    assert_eq!(
        value_of(&args_of(&h, EngineRun::Draft), "--model").as_deref(),
        Some("opus")
    );
}

#[test]
fn oneshot_runs_from_the_factory_emit_the_old_event_order_and_failure_kinds() {
    let h = Harness::new(json!({}), &[]);
    let vault = tempfile::tempdir().unwrap();
    let run = |name: &str, use_: EngineRun| {
        let cli = EngineCli {
            kind: EngineKind::Claude,
            path: fake(name).into(),
        };
        let engine = create_engine(&h.state(), use_, &cli);
        let job = Job {
            vault_dir: vault.path().to_path_buf(),
            prompt: "draft".into(),
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut events = Vec::new();
        rt.block_on(engine.run(&job, &mut |e| events.push(e)));
        events
    };
    // 위키 초안(읽기 전용) — 세션·글·도구 뒤 성공
    assert_eq!(
        run("query", EngineRun::Draft),
        vec![
            EngineEvent::Session {
                id: "sess-query-1".into()
            },
            EngineEvent::Text {
                text: "첫 답".into()
            },
            EngineEvent::Tool {
                name: "Read".into(),
                target: "/vault/wiki/apple.md".into()
            },
            EngineEvent::Done {
                ok: true,
                canceled: false
            }
        ]
    );
    // 점검 — CLI 실패는 원문과 함께 engine 실패
    assert_eq!(
        run("fail", EngineRun::Lint),
        vec![
            EngineEvent::Fail {
                reason: FailReason::Engine,
                detail: "claude exit 3 — boom".into()
            },
            EngineEvent::Done {
                ok: false,
                canceled: false
            }
        ]
    );
    // 선택 영역 고치기 — result 없이 끝나면 not-finished
    let aside = run("noresult", EngineRun::Aside);
    assert_eq!(
        aside[aside.len() - 2],
        EngineEvent::Fail {
            reason: FailReason::NotFinished,
            detail: "claude ended without a result line".into()
        }
    );
    // 위키화는 lock 을 잡고 풀어 둔다
    assert_eq!(
        run("run", EngineRun::Ingest).last(),
        Some(&EngineEvent::Done {
            ok: true,
            canceled: false
        })
    );
    assert!(!vault.path().join(".locks/vault-ingest.lock").exists());
}
