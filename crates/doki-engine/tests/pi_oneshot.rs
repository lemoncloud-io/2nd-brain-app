//! 한 번 도는 pi 실행 — 녹화본(`test/fixtures/fake-pi/recorded/`)을 내는 가짜 CLI 로 이벤트 순서(세션 → 조각·글·도구 → done),
//! 읽기 전용 인자, 실패 분류를 본다. 가짜 CLI 가 sh 스크립트라 unix 에서만 돈다. ui-hangul-ignore: 테스트 주석
#![cfg(unix)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use doki_engine::mcp::{McpKind, McpServer};
use doki_engine::oneshot::{Job, OneShot, Profile, ingest_lock};
use doki_engine::pi::{PI_EXTENSION_ENV, pi_oneshot};
use doki_engine::{EngineEvent, FailReason};

fn fake(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test/fixtures/fake-pi")
        .join(name)
        .join("pi")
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
async fn a_recorded_draft_run_streams_pieces_then_text_tools_and_done() {
    let dir = tempfile::tempdir().unwrap();
    let engine = pi_oneshot(
        fake("run"),
        Profile::Draft,
        Some("cursor/default"),
        &[],
        None,
        None,
    );
    let events = collect(&engine, dir.path(), "요약해").await;

    assert!(matches!(&events[0], EngineEvent::Session { id } if !id.is_empty()));
    assert_eq!(
        events.last(),
        Some(&EngineEvent::Done {
            ok: true,
            canceled: false
        })
    );
    assert!(!events.iter().any(|e| matches!(e, EngineEvent::Fail { .. })));
    // 조각을 이으면 블록 끝의 글과 같다
    let pieces: String = events
        .iter()
        .filter_map(|e| match e {
            EngineEvent::TextDelta { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    let texts: String = events
        .iter()
        .filter_map(|e| match e {
            EngineEvent::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(!pieces.is_empty());
    assert_eq!(pieces, texts);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, EngineEvent::ThinkingDelta { .. }))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, EngineEvent::Thinking { .. }))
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
        [
            ("Glob", "**/apple.md"),
            ("Glob", ""),
            ("Glob", "**/{AGENTS.md,CLAUDE.md,README.md,.cursorrules}"),
            ("Read", "apple.md")
        ]
    );

    // 읽기 전용 · 사용자 MCP 없음 · 프롬프트는 stdin · 보관함에서 돈다
    let args = lines_in(dir.path(), "args.txt");
    assert_eq!(&args[..3], ["-p", "--mode", "json"]);
    assert_eq!(
        value_of(&args, "--tools").as_deref(),
        Some("read,grep,find,ls")
    );
    assert!(args.contains(&"--no-mcp".to_string()));
    assert!(args.contains(&"--no-session".to_string()));
    assert_eq!(
        value_of(&args, "--model").as_deref(),
        Some("cursor/default")
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("stdin.txt")).unwrap(),
        "요약해"
    );
    assert_eq!(
        fs::canonicalize(lines_in(dir.path(), "cwd.txt")[0].as_str()).unwrap(),
        fs::canonicalize(dir.path()).unwrap()
    );
    assert_eq!(fs::read_to_string(dir.path().join("ext.txt")).unwrap(), "");
}

#[tokio::test]
async fn a_provider_error_fails_the_run_even_though_pi_exits_zero() {
    let dir = tempfile::tempdir().unwrap();
    let engine = pi_oneshot(fake("api-error"), Profile::Lint, None, &[], None, None);
    let events = collect(&engine, dir.path(), "p").await;
    assert_eq!(
        events[events.len() - 2..],
        [
            EngineEvent::Fail {
                reason: FailReason::Engine,
                detail: "model 'nope:1b' not found".into()
            },
            DONE_FAIL
        ]
    );
}

#[tokio::test]
async fn a_cli_error_carries_the_stderr_line() {
    let dir = tempfile::tempdir().unwrap();
    let engine = pi_oneshot(
        fake("fail"),
        Profile::Query,
        Some("nope/x"),
        &[],
        None,
        None,
    );
    let events = collect(&engine, dir.path(), "p").await;
    match &events[..] {
        [
            EngineEvent::Fail {
                reason: FailReason::Engine,
                detail,
            },
            done,
        ] => {
            assert!(detail.starts_with("pi exit 1"), "{detail}");
            assert!(detail.contains("not found"), "{detail}");
            assert_eq!(done, &DONE_FAIL);
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn ending_without_agent_end_is_not_finished() {
    let dir = tempfile::tempdir().unwrap();
    let engine = pi_oneshot(fake("noresult"), Profile::Draft, None, &[], None, None);
    let events = collect(&engine, dir.path(), "p").await;
    assert_eq!(
        events[events.len() - 2..],
        [
            EngineEvent::Fail {
                reason: FailReason::NotFinished,
                detail: "pi ended without an agent_end line".into()
            },
            DONE_FAIL
        ]
    );
}

#[tokio::test]
async fn only_an_ingest_run_waits_for_the_vault_lock() {
    // 다른 위키화가 lock 을 쥐고 있다(살아 있는 pid = 이 테스트)
    let dir = tempfile::tempdir().unwrap();
    let lock = ingest_lock(dir.path());
    fs::create_dir_all(lock.parent().unwrap()).unwrap();
    fs::write(&lock, std::process::id().to_string()).unwrap();
    let ingest = pi_oneshot(fake("run"), Profile::Ingest, None, &[], None, None);
    assert_eq!(
        collect(&ingest, dir.path(), "p").await,
        [
            EngineEvent::Fail {
                reason: FailReason::IngestRunning,
                detail: String::new()
            },
            DONE_FAIL
        ]
    );
    let draft = pi_oneshot(fake("run"), Profile::Draft, None, &[], None, None);
    assert_eq!(
        collect(&draft, dir.path(), "p").await.last(),
        Some(&EngineEvent::Done {
            ok: true,
            canceled: false
        })
    );
}

#[tokio::test]
async fn mcp_servers_reach_pi_through_the_extension_setting() {
    let dir = tempfile::tempdir().unwrap();
    let server = McpServer {
        name: "docs".into(),
        enabled: true,
        kind: McpKind::Stdio,
        command: "node".into(),
        args: vec!["docs.mjs".into()],
        env: BTreeMap::from([("TOKEN".to_string(), "t".to_string())]),
        url: String::new(),
    };
    let ext = dir.path().join("doki-pi-extension.ts");
    let env = vec![
        ("PATH".to_string(), "/usr/bin:/bin".to_string()),
        (PI_EXTENSION_ENV.to_string(), "stale".to_string()),
    ];
    let engine = pi_oneshot(
        fake("run"),
        Profile::Query,
        None,
        &[server],
        Some(env),
        Some(&ext),
    );
    collect(&engine, dir.path(), "p").await;
    let args = lines_in(dir.path(), "args.txt");
    assert_eq!(
        value_of(&args, "-e"),
        Some(ext.to_string_lossy().into_owned())
    );
    assert_eq!(
        value_of(&args, "--tools").as_deref(),
        Some("read,grep,find,ls,mcp__docs__*")
    );
    assert!(!args.contains(&"--no-mcp".to_string()));
    let config: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(dir.path().join("ext.txt")).unwrap()).unwrap();
    assert_eq!(config["mcpServers"]["docs"]["command"], "node");
    assert_eq!(config["mcpServers"]["docs"]["env"]["TOKEN"], "t");
    assert_eq!(config["mcpServers"]["docs"]["exposure"], "direct");
}
#[tokio::test]
async fn only_a_draft_run_streams_pieces() {
    let dir = tempfile::tempdir().unwrap();
    let lint = pi_oneshot(fake("run"), Profile::Lint, None, &[], None, None);
    let events = collect(&lint, dir.path(), "점검해").await;
    assert!(
        !events.iter().any(|e| matches!(
            e,
            EngineEvent::TextDelta { .. } | EngineEvent::ThinkingDelta { .. }
        )),
        "{events:?}"
    );
    // 조각을 버려도 블록 끝의 글은 그대로 온다
    assert!(events.iter().any(|e| matches!(e, EngineEvent::Text { .. })));
    assert_eq!(
        events.last(),
        Some(&EngineEvent::Done {
            ok: true,
            canceled: false
        })
    );
}
