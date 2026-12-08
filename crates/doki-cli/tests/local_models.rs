//! 로컬 모델(ollama) 감지 — 가짜 ollama(`/api/tags` 만 답하는 작은 HTTP)로 목록 넣기·거르기·꺼짐·멈춤을 보고,
//! 로컬 모델만 있을 때 기본 모델을 본다. 실행마다 덧씌우는 길은 src-tauri `ipc_engine_*`·doki-chat 세션 시험, 진짜 ollama 로 도는 시험은 `--ignored`. ui-hangul-ignore: 테스트 주석
#![cfg(unix)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use doki_cli::EngineKind;
use doki_cli::local::{OLLAMA_URL_ENV, detect_local_models, parse_ollama_tags};
use doki_cli::models::ModelCache;
use doki_cli::resolve::Env;
use doki_engine::EngineEvent;
use doki_engine::local::LOCAL_MODELS_ENV;
use doki_engine::oneshot::{Job, Profile};

const TAGS: &str = r#"{"models":[
 {"name":"qwen3:4b","details":{"context_length":262144},"capabilities":["completion","tools","thinking"]},
 {"name":"gemma3:latest","details":{},"capabilities":["completion","vision"]},
 {"name":"nomic-embed-text:latest","capabilities":["embedding"]}
]}"#;

/// `/api/tags` 에 body 를 답하는 서버 — stuck 이면 받기만 하고 답하지 않는다
fn fake_ollama(body: &'static str, stuck: bool) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            if stuck {
                std::thread::sleep(Duration::from_secs(3));
                continue;
            }
            let reply = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    url
}

fn env_with(url: &str) -> Env {
    Env::from([
        (OLLAMA_URL_ENV.to_string(), url.to_string()),
        (
            "PATH".to_string(),
            std::env::var("PATH").unwrap_or_default(),
        ),
    ])
}

fn fixture(path: &str) -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test/fixtures")
        .join(path)
        .to_string_lossy()
        .into_owned()
}

#[tokio::test]
async fn ollama_models_that_can_use_tools_join_the_pi_and_opencode_lists() {
    let env = env_with(&fake_ollama(TAGS, false));
    let cache = ModelCache::new(Duration::from_secs(600));
    let pi = cache
        .models(EngineKind::Pi, &fixture("fake-pi/session/pi"), &env)
        .await
        .unwrap();
    assert_eq!(pi, ["zai/glm-5.3", "ollama/qwen3:4b"]);
    let local = cache.local().unwrap();
    assert_eq!(local.models.len(), 1);
    assert_eq!(local.models[0].context, Some(262_144));
    assert!(local.models[0].reasoning);
    let opencode = cache
        .models(
            EngineKind::Opencode,
            &fixture("fake-opencode/session/opencode"),
            &env,
        )
        .await
        .unwrap();
    assert_eq!(opencode, ["opencode/big-pickle", "ollama/qwen3:4b"]);
    // Claude·Codex 는 목록을 쓰지 않는다
    assert_eq!(
        cache
            .models(EngineKind::Claude, "/nonexistent/claude", &env)
            .await
            .unwrap(),
        Vec::<String>::new()
    );
}

#[tokio::test]
async fn with_no_cli_models_the_first_local_model_becomes_the_default() {
    let env = env_with(&fake_ollama(TAGS, false));
    let cache = ModelCache::new(Duration::from_secs(600));
    let empty = fixture("fake-pi/empty/pi");
    assert_eq!(
        cache.models(EngineKind::Pi, &empty, &env).await.unwrap(),
        ["ollama/qwen3:4b"]
    );
    assert_eq!(
        cache.local_default(EngineKind::Pi, &empty).as_deref(),
        Some("ollama/qwen3:4b")
    );
    // 잊으면 CLI 에게 다시 묻는다 — 같은 목록이 다시 온다
    cache.forget(EngineKind::Pi, &empty);
    assert_eq!(
        cache.models(EngineKind::Pi, &empty, &env).await.unwrap(),
        ["ollama/qwen3:4b"]
    );
    // CLI 에 쓸 모델이 있으면 CLI 기본 모델 그대로
    let listed = fixture("fake-pi/session/pi");
    cache.models(EngineKind::Pi, &listed, &env).await.unwrap();
    assert_eq!(cache.local_default(EngineKind::Pi, &listed), None);
    // ollama 가 꺼지면 로컬 기본도 없다
    let closed = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", listener.local_addr().unwrap())
    };
    assert!(
        cache
            .models(EngineKind::Pi, &empty, &env_with(&closed))
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(cache.local_default(EngineKind::Pi, &empty), None);
}

#[tokio::test]
async fn a_missing_or_stuck_ollama_means_no_local_models_quickly() {
    let closed = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", listener.local_addr().unwrap())
    };
    assert_eq!(detect_local_models(&env_with(&closed)).await, None);
    let stuck = fake_ollama(TAGS, true);
    let started = Instant::now();
    assert_eq!(detect_local_models(&env_with(&stuck)).await, None);
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
    // 감지가 끝나면 지난 목록도 지운다 — 꺼진 ollama 를 덧씌우지 않게
    let cache = ModelCache::new(Duration::from_secs(600));
    let up = env_with(&fake_ollama(TAGS, false));
    cache
        .models(EngineKind::Pi, &fixture("fake-pi/session/pi"), &up)
        .await
        .unwrap();
    assert!(cache.local().is_some());
    let pi = cache
        .models(
            EngineKind::Pi,
            &fixture("fake-pi/session/pi"),
            &env_with(&closed),
        )
        .await
        .unwrap();
    assert_eq!(pi, ["zai/glm-5.3"]);
    assert_eq!(cache.local(), None);
}

#[test]
fn an_old_ollama_without_capabilities_keeps_everything_but_embeddings() {
    let local = parse_ollama_tags(
        r#"{"models":[{"name":"llama3:8b"},{"name":"nomic-embed-text:latest"}]}"#,
        "http://127.0.0.1:11434",
    )
    .unwrap();
    assert_eq!(local.names(), ["ollama/llama3:8b"]);
    assert_eq!(parse_ollama_tags(r#"{"models":[]}"#, "x"), None);
    assert_eq!(parse_ollama_tags("not json", "x"), None);
}

/// 진짜 ollama + 진짜 pi·opencode 로 한 번씩 — `DOKI_REAL_PI=… DOKI_REAL_OPENCODE=… cargo test -p doki-cli --test local_models -- --ignored`.
/// 모델은 ollama 의 첫 도구 모델. 도구를 부를 일이 없는 질문만 한다
#[tokio::test]
#[ignore = "real ollama, pi and opencode"]
async fn real_pi_and_opencode_answer_with_a_local_model() {
    let env: Env = std::env::vars().collect();
    let local = detect_local_models(&env)
        .await
        .expect("ollama with a tool model");
    let model = local.names()[0].clone();
    for (name, var) in [("pi", "DOKI_REAL_PI"), ("opencode", "DOKI_REAL_OPENCODE")] {
        let Ok(cli) = std::env::var(var) else {
            continue;
        };
        // 모델 고르기 목록 — 로그인한 제공자의 모델 + ollama 모델
        let kind = if name == "pi" {
            EngineKind::Pi
        } else {
            EngineKind::Opencode
        };
        let listed = ModelCache::new(Duration::from_secs(600))
            .models(kind, &cli, &env)
            .await
            .unwrap();
        let locals: Vec<&String> = listed.iter().filter(|m| m.starts_with("ollama/")).collect();
        eprintln!("{name} lists {} models, local: {locals:?}", listed.len());
        assert!(listed.contains(&model), "{name}: {listed:?}");
        assert!(
            listed.len() > locals.len(),
            "{name}: signed-in provider models"
        );
        let mut run_env: Vec<(String, String)> = env.clone().into_iter().collect();
        run_env.push((
            LOCAL_MODELS_ENV.to_string(),
            serde_json::to_string(&local).unwrap(),
        ));
        let dir = tempfile::tempdir().unwrap();
        let extension = doki_engine::pi::write_pi_extension(dir.path()).unwrap();
        let engine = match name {
            "pi" => doki_engine::pi::pi_oneshot(
                cli.into(),
                Profile::Query,
                Some(&model),
                &[],
                Some(run_env),
                Some(&extension),
            ),
            _ => doki_engine::opencode::opencode_oneshot(
                cli.into(),
                Profile::Query,
                Some(&model),
                &[],
                Some(run_env),
            ),
        };
        let vault = tempfile::tempdir().unwrap();
        let job = Job {
            vault_dir: vault.path().to_path_buf(),
            prompt: "Reply with exactly the word PONG and nothing else. Do not use any tools."
                .into(),
        };
        let mut events = Vec::new();
        engine.run(&job, &mut |e| events.push(e)).await;
        eprintln!("{name} {model}: {events:?}");
        assert_eq!(
            events.last(),
            Some(&EngineEvent::Done {
                ok: true,
                canceled: false
            }),
            "{name}"
        );
        let text: String = events
            .iter()
            .filter_map(|e| match e {
                EngineEvent::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert!(text.to_uppercase().contains("PONG"), "{name}: {text}");
    }
}
