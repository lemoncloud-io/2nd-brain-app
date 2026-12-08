//! opencode 엔진 — 원샷 엔진 팩토리가 용도마다 읽기 전용 에이전트·모델·MCP(고치기만)로 가짜 opencode 를 돌려 Claude 와 같은 EngineEvent 순서를 내는지.
//! 가짜 CLI 가 sh 스크립트라 unix 에서만 돈다. ui-hangul-ignore: 테스트 주석
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};

use doki_cli::EngineKind;
use doki_cli::resolve::Env;
use doki_engine::EngineEvent;
use doki_engine::local::LOCAL_MODELS_ENV;
use doki_engine::oneshot::{Job, OneShot};
use doki_engine::opencode::OPENCODE_CONFIG_ENV;
use doki_lib::engine::{EngineCli, EngineRun, create_engine};
use doki_lib::{AppInfo, AppState};
use doki_settings::SettingsStore;
use serde_json::{Value, json};

fn fake(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../test/fixtures/fake-opencode")
        .join(name)
        .join("opencode")
}

struct Harness {
    state: AppState,
    _home: tempfile::TempDir,
}

impl Harness {
    fn new(settings: Value) -> Self {
        Self::with_env(settings, &[])
    }

    fn with_env(settings: Value, extra: &[(&str, &str)]) -> Self {
        let home = tempfile::tempdir().unwrap();
        let data = home.path().join("data");
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join("settings.json"), settings.to_string()).unwrap();
        let env: Env = [
            (
                "HOME".to_string(),
                home.path().to_string_lossy().into_owned(),
            ),
            ("PATH".to_string(), "/usr/bin:/bin".to_string()),
        ]
        .into_iter()
        .chain(
            extra
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string())),
        )
        .collect();
        let state = AppState::new(SettingsStore::new(&data), AppInfo::current("0"), |_, _| {})
            .with_base_env(env);
        Self { state, _home: home }
    }

    fn engine(&self, name: &str, run: EngineRun) -> OneShot {
        let cli = EngineCli {
            kind: EngineKind::Opencode,
            path: fake(name),
        };
        create_engine(&self.state, run, &cli)
    }

    fn args(&self, run: EngineRun) -> Vec<String> {
        (self.engine("run", run).spec().args)(Path::new("/vault"))
    }
}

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

fn value_of(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .map(|i| args[i + 1].clone())
}

fn config(engine: &OneShot) -> Value {
    let env = engine.spec().env.clone().unwrap();
    let raw = env
        .iter()
        .find(|(k, _)| k == OPENCODE_CONFIG_ENV)
        .map(|(_, v)| v.clone())
        .unwrap();
    serde_json::from_str(&raw).unwrap()
}

#[test]
fn each_use_reads_only_gets_its_model_and_only_the_selection_fix_gets_mcp() {
    let h = Harness::new(
        json!({"engine": "opencode", "model": "opencode/big-pickle", "draftModel": "opencode-go/glm-5.3", "mcpServers": [
            {"name": "docs", "enabled": true, "kind": "http", "url": "https://d.example/mcp"}
        ]}),
    );
    for run in [EngineRun::Draft, EngineRun::Lint, EngineRun::Aside] {
        let doki = config(&h.engine("run", run))["agent"]["doki"].clone();
        assert_eq!(doki["permission"]["*"], "deny", "{run:?}");
        assert!(doki["tools"].get("write").is_none(), "{run:?}");
        assert_eq!(value_of(&h.args(run), "--agent").as_deref(), Some("doki"));
    }
    assert_eq!(
        value_of(&h.args(EngineRun::Draft), "-m").as_deref(),
        Some("opencode-go/glm-5.3")
    );
    assert_eq!(
        value_of(&h.args(EngineRun::Lint), "-m").as_deref(),
        Some("opencode/big-pickle")
    );
    let aside = config(&h.engine("run", EngineRun::Aside));
    assert_eq!(aside["mcp"]["docs"]["url"], "https://d.example/mcp");
    assert_eq!(aside["agent"]["doki"]["tools"]["docs_*"], true);
    for run in [EngineRun::Draft, EngineRun::Lint] {
        assert!(
            config(&h.engine("run", run)).get("mcp").is_none(),
            "{run:?}"
        );
    }
}

#[test]
fn a_lint_run_ends_done_with_the_cli_folder_on_path() {
    let h = Harness::new(json!({"engine": "opencode"}));
    let engine = h.engine("run", EngineRun::Lint);
    let env = engine.spec().env.clone().unwrap();
    let path = env
        .iter()
        .find(|(k, _)| k == "PATH")
        .map(|(_, v)| v.clone())
        .unwrap();
    let dir = fake("run").parent().unwrap().to_string_lossy().into_owned();
    assert!(path.starts_with(&dir), "{path}");

    let vault = tempfile::tempdir().unwrap();
    let job = Job {
        vault_dir: vault.path().to_path_buf(),
        prompt: "p".into(),
    };
    let mut events = Vec::new();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(engine.run(&job, &mut |e| events.push(e)));
    assert!(events.iter().any(|e| matches!(e, EngineEvent::Text { .. })));
    assert_eq!(
        events.last(),
        Some(&EngineEvent::Done {
            ok: true,
            canceled: false
        })
    );
}
#[test]
fn with_only_ollama_models_a_run_uses_the_first_one_through_a_provider_overlay() {
    let url = fake_ollama();
    let h = Harness::with_env(json!({"engine": "opencode"}), &[("DOKI_OLLAMA_URL", &url)]);
    // 상태 확인이 목록을 읽으며 ollama 를 감지한다 — 이 CLI 는 쓸 모델이 없어 로컬 모델만 남는다
    let env = h.state.cli_env();
    let listed = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(h.state.models().models(
            EngineKind::Opencode,
            &fake("empty").to_string_lossy(),
            &env,
        ))
        .unwrap();
    assert_eq!(listed, ["ollama/qwen3:4b"]);
    let engine = h.engine("empty", EngineRun::Draft);
    let args = (engine.spec().args)(Path::new("/vault"));
    let run_env = engine.spec().env.clone().unwrap();
    // 앱 안의 전달용 변수는 CLI 에 닿지 않는다
    assert!(!run_env.iter().any(|(k, _)| k == LOCAL_MODELS_ENV));
    assert_eq!(value_of(&args, "-m").as_deref(), Some("ollama/qwen3:4b"));
    let config = config(&engine);
    assert_eq!(
        config["provider"]["ollama"]["options"]["baseURL"],
        format!("{url}/v1")
    );
    assert_eq!(
        config["provider"]["ollama"]["models"]["qwen3:4b"]["name"],
        "qwen3:4b"
    );
    assert_eq!(config["agent"]["doki"]["permission"]["*"], "deny");
}
