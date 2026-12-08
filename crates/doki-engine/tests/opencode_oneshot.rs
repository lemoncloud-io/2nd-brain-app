//! 한 번 도는 opencode 실행 — 녹화본(`test/fixtures/fake-opencode/recorded/`)을 내는 가짜 CLI 로 이벤트 순서,
//! 읽기 전용 설정, 플러그인 소음, 실패 분류를 본다. 가짜 CLI 가 sh 스크립트라 unix 에서만 돈다. ui-hangul-ignore: 테스트 주석
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};

use doki_engine::oneshot::{Job, OneShot, Profile};
use doki_engine::opencode::{
    OPENCODE_CONFIG_ENV, OPENCODE_NO_PROJECT_CONFIG_ENV, opencode_oneshot,
};
use doki_engine::{EngineEvent, FailReason};
use serde_json::Value;

fn fake(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test/fixtures/fake-opencode")
        .join(name)
        .join("opencode")
}

async fn collect(engine: &OneShot, dir: &Path, prompt: &str) -> Vec<EngineEvent> {
    let mut events = Vec::new();
    let job = Job {
        vault_dir: dir.to_path_buf(),
        prompt: prompt.into(),
    };
    engine.run(&job, &mut |e| events.push(e)).await;
    events
}

fn lines_in(dir: &Path, file: &str) -> Vec<String> {
    fs::read_to_string(dir.join(file))
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect()
}

fn value_of(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .map(|i| args[i + 1].clone())
}

const DONE_FAIL: EngineEvent = EngineEvent::Done {
    ok: false,
    canceled: false,
};

#[tokio::test]
async fn a_recorded_run_passes_plugin_noise_and_ends_with_text_and_done() {
    let dir = tempfile::tempdir().unwrap();
    let env = vec![
        ("PATH".to_string(), "/usr/bin:/bin".to_string()),
        (
            OPENCODE_CONFIG_ENV.to_string(),
            "{\"stale\":true}".to_string(),
        ),
        (OPENCODE_NO_PROJECT_CONFIG_ENV.to_string(), "0".to_string()),
    ];
    let engine = opencode_oneshot(
        fake("run"),
        Profile::Draft,
        Some("opencode/big-pickle"),
        &[],
        Some(env),
    );
    let events = collect(&engine, dir.path(), "요약해").await;

    assert!(matches!(&events[0], EngineEvent::Session { id } if id.starts_with("ses_")));
    assert!(
        !events.iter().any(|e| matches!(e, EngineEvent::Fail { .. })),
        "{events:?}"
    );
    let tools: Vec<(&str, &str)> = events
        .iter()
        .filter_map(|e| match e {
            EngineEvent::Tool { name, target } => Some((name.as_str(), target.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(
        tools,
        [("Glob", "**/apple.md"), ("Read", "/vault/apple.md")]
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, EngineEvent::Text { text } if text.contains("apple.md")))
    );
    assert_eq!(
        events.last(),
        Some(&EngineEvent::Done {
            ok: true,
            canceled: false
        })
    );

    let args = lines_in(dir.path(), "args.txt");
    assert_eq!(&args[..3], ["run", "--format", "json"]);
    assert_eq!(value_of(&args, "--agent").as_deref(), Some("doki"));
    assert_eq!(
        value_of(&args, "--dir"),
        Some(dir.path().to_string_lossy().into_owned())
    );
    assert_eq!(
        value_of(&args, "-m").as_deref(),
        Some("opencode/big-pickle")
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("stdin.txt")).unwrap(),
        "요약해"
    );
    // 앱 설정이 사용자 환경의 같은 변수를 갈아 끼운다 — 읽기 전용 에이전트
    let config: Value =
        serde_json::from_str(&fs::read_to_string(dir.path().join("config.txt")).unwrap()).unwrap();
    assert!(config.get("stale").is_none());
    assert_eq!(config["agent"]["doki"]["permission"]["*"], "deny");
    assert!(config["agent"]["doki"]["tools"].get("write").is_none());
    // 보관함 안의 opencode 설정·플러그인은 읽지 않는다(사용자 환경의 같은 변수도 갈아 끼운다)
    assert_eq!(
        fs::read_to_string(dir.path().join("no-project-config.txt")).unwrap(),
        "1"
    );
}

#[tokio::test]
async fn without_a_model_the_users_default_model_runs() {
    let dir = tempfile::tempdir().unwrap();
    let engine = opencode_oneshot(fake("run"), Profile::Lint, None, &[], None);
    collect(&engine, dir.path(), "p").await;
    assert!(!lines_in(dir.path(), "args.txt").contains(&"-m".to_string()));
}

#[tokio::test]
async fn an_unknown_model_fails_with_the_server_message() {
    let dir = tempfile::tempdir().unwrap();
    let engine = opencode_oneshot(
        fake("bad-model"),
        Profile::Query,
        Some("opencode/no-such-model"),
        &[],
        None,
    );
    let events = collect(&engine, dir.path(), "p").await;
    assert_eq!(
        events,
        [
            EngineEvent::Fail {
                reason: FailReason::Engine,
                detail: "Unexpected server error. Check server logs for details.".into()
            },
            DONE_FAIL
        ]
    );
}

#[tokio::test]
async fn ending_on_a_tool_step_is_not_finished() {
    let dir = tempfile::tempdir().unwrap();
    let engine = opencode_oneshot(fake("noresult"), Profile::Draft, None, &[], None);
    let events = collect(&engine, dir.path(), "p").await;
    assert_eq!(
        events[events.len() - 2..],
        [
            EngineEvent::Fail {
                reason: FailReason::NotFinished,
                detail: "opencode ended without a final step".into()
            },
            DONE_FAIL
        ]
    );
}
