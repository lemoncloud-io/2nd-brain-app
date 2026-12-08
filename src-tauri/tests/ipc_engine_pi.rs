//! pi 엔진 — 원샷 엔진 팩토리가 용도마다 읽기 전용 도구·모델·MCP(고치기만)로 가짜 pi 를 돌려 Claude 와 같은 EngineEvent 순서를 내는지.
//! 가짜 CLI 가 sh 스크립트라 unix 에서만 돈다. ui-hangul-ignore: 테스트 주석
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};

use doki_cli::EngineKind;
use doki_cli::resolve::Env;
use doki_engine::EngineEvent;
use doki_engine::local::LOCAL_MODELS_ENV;
use doki_engine::oneshot::{Job, OneShot};
use doki_engine::pi::{PI_EXTENSION_ENV, PI_EXTENSION_FILE};
use doki_lib::engine::{EngineCli, EngineRun, create_engine};
use doki_lib::{AppInfo, AppState};
use doki_settings::SettingsStore;
use serde_json::{Value, json};

fn fake(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../test/fixtures/fake-pi")
        .join(name)
        .join("pi")
}

struct Harness {
    state: AppState,
    data: PathBuf,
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
        Self {
            state,
            data,
            _home: home,
        }
    }

    fn engine(&self, name: &str, run: EngineRun) -> OneShot {
        let cli = EngineCli {
            kind: EngineKind::Pi,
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

#[test]
fn each_use_reads_only_gets_its_model_and_only_the_selection_fix_gets_mcp() {
    let h = Harness::new(
        json!({"engine": "pi", "model": "zai/glm-5.3", "draftModel": "cursor/claude-4.5-sonnet", "mcpServers": [
            {"name": "docs", "enabled": true, "kind": "http", "url": "https://d.example/mcp"}
        ]}),
    );
    for run in [EngineRun::Draft, EngineRun::Lint, EngineRun::Aside] {
        let args = h.args(run);
        let tools = value_of(&args, "--tools").unwrap();
        assert!(tools.starts_with("read,grep,find,ls"), "{run:?} {tools}");
        assert!(
            !tools.contains("write") && !tools.contains("bash"),
            "{run:?}"
        );
    }
    assert_eq!(
        value_of(&h.args(EngineRun::Draft), "--model").as_deref(),
        Some("cursor/claude-4.5-sonnet")
    );
    assert_eq!(
        value_of(&h.args(EngineRun::Lint), "--model").as_deref(),
        Some("zai/glm-5.3")
    );
    // 고치기만 MCP — 확장은 앱 데이터 폴더, 설정은 환경 변수로
    let aside = h.engine("run", EngineRun::Aside);
    let args = (aside.spec().args)(Path::new("/vault"));
    let ext = h.data.join(PI_EXTENSION_FILE);
    assert_eq!(
        value_of(&args, "-e"),
        Some(ext.to_string_lossy().into_owned())
    );
    assert!(ext.is_file());
    assert_eq!(
        value_of(&args, "--tools").as_deref(),
        Some("read,grep,find,ls,mcp__docs__*")
    );
    let env = aside.spec().env.clone().unwrap();
    let config = env
        .iter()
        .find(|(k, _)| k == PI_EXTENSION_ENV)
        .map(|(_, v)| v.clone())
        .unwrap();
    assert!(config.contains("https://d.example/mcp"), "{config}");
    for run in [EngineRun::Draft, EngineRun::Lint] {
        let args = h.args(run);
        assert!(args.contains(&"--no-mcp".to_string()), "{run:?}");
        assert!(!args.contains(&"-e".to_string()), "{run:?}");
    }
}

#[test]
fn a_draft_run_streams_pieces_with_the_cli_folder_on_path() {
    let h = Harness::new(json!({"engine": "pi"}));
    let engine = h.engine("run", EngineRun::Draft);
    // npm 으로 깐 pi 는 옆의 node 가 필요하다 — CLI 폴더가 PATH 맨 앞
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
    assert!(
        events
            .iter()
            .any(|e| matches!(e, EngineEvent::TextDelta { .. }))
    );
    assert_eq!(
        events.last(),
        Some(&EngineEvent::Done {
            ok: true,
            canceled: false
        })
    );
}
#[test]
fn with_only_ollama_models_a_run_uses_the_first_one_through_the_extension() {
    let url = fake_ollama();
    let h = Harness::with_env(json!({"engine": "pi"}), &[("DOKI_OLLAMA_URL", &url)]);
    // 상태 확인이 목록을 읽으며 ollama 를 감지한다 — 이 CLI 는 쓸 모델이 없어 로컬 모델만 남는다
    let env = h.state.cli_env();
    let listed = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(
            h.state
                .models()
                .models(EngineKind::Pi, &fake("empty").to_string_lossy(), &env),
        )
        .unwrap();
    assert_eq!(listed, ["ollama/qwen3:4b"]);
    let engine = h.engine("empty", EngineRun::Draft);
    let args = (engine.spec().args)(Path::new("/vault"));
    let run_env = engine.spec().env.clone().unwrap();
    // 앱 안의 전달용 변수는 CLI 에 닿지 않는다
    assert!(!run_env.iter().any(|(k, _)| k == LOCAL_MODELS_ENV));
    assert_eq!(
        value_of(&args, "--model").as_deref(),
        Some("ollama/qwen3:4b")
    );
    assert!(value_of(&args, "-e").is_some_and(|e| e.ends_with(PI_EXTENSION_FILE)));
    assert!(args.contains(&"--no-mcp".to_string()));
    let config: Value = serde_json::from_str(
        &run_env
            .iter()
            .find(|(k, _)| k == PI_EXTENSION_ENV)
            .map(|(_, v)| v.clone())
            .unwrap(),
    )
    .unwrap();
    assert_eq!(config["ollama"]["baseUrl"], format!("{url}/v1"));
    assert_eq!(config["ollama"]["models"][0]["id"], "qwen3:4b");
}
