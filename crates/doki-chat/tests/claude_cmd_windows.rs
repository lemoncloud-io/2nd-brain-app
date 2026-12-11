//! Windows 에서 Claude CLI 가 `.cmd` 일 때 — 줄바꿈이 든 시스템 프롬프트를 인자로 넘기면 Rust 가 띄우기를 거절한다
//! (`batch file arguments are invalid`). 가짜 claude(`test/fixtures/fake-claude/session/claude`)를 `.cmd` 로 감싸
//! 세션을 열고 한 턴이 끝까지 가는지, 프롬프트가 파일로 갔는지 본다. Windows 에서만 돈다.
//! ui-hangul-ignore: 테스트 — 시스템 프롬프트 글
#![cfg(windows)]

use std::path::PathBuf;
use std::time::Duration;

use doki_chat::claude::{ClaudeSessionOptions, open_claude_session};
use doki_chat::{ChatSession, SessionSpec, SessionTurn};
use doki_engine::EngineEvent;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cmd_cli_starts_a_turn_with_a_multiline_system_prompt() {
    let vault = tempfile::tempdir().unwrap();
    let spawns = vault.path().join("spawn.log");
    let spec = SessionSpec {
        engine: "claude".into(),
        cli: PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../test/fixtures/fake-claude/session/claude.cmd"),
        vault_dir: vault.path().to_path_buf(),
        system: "규칙 하나\n규칙 둘".into(),
        mcp: Vec::new(),
        user_settings: true,
        model: None,
        effort: None,
        resume: None,
        env: vec![(
            "FAKE_CLAUDE_SPAWN_LOG".into(),
            spawns.to_string_lossy().into_owned(),
        )],
    };
    let session = open_claude_session(
        spec,
        ClaudeSessionOptions {
            turn_timeout: Duration::from_secs(30),
            interrupt_grace: Duration::from_secs(5),
            control_timeout: Duration::from_secs(20),
        },
    );
    let mut rx = session.turn(SessionTurn {
        prompt: "hello".into(),
        readonly: true,
        ..SessionTurn::default()
    });
    let mut events = Vec::new();
    while let Some(event) = tokio::time::timeout(Duration::from_secs(30), rx.recv())
        .await
        .expect("event within 30s")
    {
        events.push(event);
    }
    assert!(
        matches!(
            events.last(),
            Some(EngineEvent::Done {
                ok: true,
                canceled: false
            })
        ),
        "{events:?}"
    );
    let log = std::fs::read_to_string(&spawns).unwrap();
    assert!(log.contains("--append-system-prompt-file"), "{log}");
    session.close();
}
