//! 한 번 도는 Codex 실행 — Electron 판 `codex-engine.test.ts` 사례를 같은 가짜 CLI(`test/fixtures/fake-codex`, codex-cli 녹화본)로
//! 돌려 Claude 와 같은 EngineEvent 순서(세션 → 진행 → 글 → done)와 실패 분류를 낸다(AC-17). 가짜 CLI 가 sh 스크립트라 unix 에서만 돈다.
//! ui-hangul-ignore: 테스트 주석
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use doki_engine::codex::codex_oneshot;
use doki_engine::mcp::{McpKind, McpServer};
use doki_engine::oneshot::{Job, OneShot, Profile, ingest_lock};
use doki_engine::{EngineEvent, FailReason};

fn fake(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test/fixtures/fake-codex")
        .join(name)
        .join("codex")
}

fn engine(name: &str, profile: Profile) -> OneShot {
    codex_oneshot(fake(name), profile, None, &[], None)
}

async fn collect_with(engine: &OneShot, dir: &Path, prompt: &str) -> Vec<EngineEvent> {
    let mut events = Vec::new();
    let job = Job {
        vault_dir: dir.to_path_buf(),
        prompt: prompt.into(),
    };
    engine.run(&job, &mut |e| events.push(e)).await;
    events
}

async fn collect(engine: &OneShot, dir: &Path) -> Vec<EngineEvent> {
    collect_with(engine, dir, "p").await
}

fn args_in(dir: &Path) -> Vec<String> {
    fs::read_to_string(dir.join("args.txt"))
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

const DONE_OK: EngineEvent = EngineEvent::Done {
    ok: true,
    canceled: false,
};
const DONE_FAIL: EngineEvent = EngineEvent::Done {
    ok: false,
    canceled: false,
};

fn is_alive(pid: i32) -> bool {
    nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_ok()
}

#[tokio::test]
async fn a_recorded_run_becomes_session_tool_text_and_an_ok_done_in_claude_order() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        collect(&engine("run", Profile::Query), dir.path()).await,
        vec![
            EngineEvent::Session {
                id: "01a0a3c6-e87b-7180-9581-f0f385e21f01".into()
            },
            // 명령은 started 에서 한 번만 — completed 는 같은 명령의 결과다
            EngineEvent::Tool {
                name: "command".into(),
                target: r#"/bin/zsh -lc "sed '/"'^[[:space:]]*$/d'"' note.md | sed -n '2p'""#
                    .into()
            },
            EngineEvent::Text {
                text: "hello vault".into()
            },
            DONE_OK
        ]
    );
}

#[tokio::test]
async fn a_failed_turn_is_one_engine_failure_with_the_inner_message_and_warnings_are_not_errors() {
    let dir = tempfile::tempdir().unwrap();
    let events = collect(&engine("fail", Profile::Query), dir.path()).await;
    assert_eq!(
        events,
        vec![
            EngineEvent::Session {
                id: "01a0a3c7-8e7b-7db0-9480-0c24606c0485".into()
            },
            EngineEvent::Fail {
                reason: FailReason::Engine,
                detail: "The 'no-such-model-xyz' model is not supported when using Codex with a ChatGPT account.".into()
            },
            DONE_FAIL
        ]
    );
}

#[tokio::test]
async fn a_workspace_write_run_reports_each_changed_file_once() {
    let dir = tempfile::tempdir().unwrap();
    let events = collect(&engine("write", Profile::Ingest), dir.path()).await;
    let changes: Vec<&EngineEvent> = events
        .iter()
        .filter(|e| matches!(e, EngineEvent::FileChange { .. }))
        .collect();
    assert_eq!(
        changes,
        [&EngineEvent::FileChange {
            path: "/private/tmp/codex-probe-root/codex-write/note.md".into()
        }]
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, EngineEvent::Tool { .. }))
            .count(),
        3
    );
    assert_eq!(events.last(), Some(&DONE_OK));
    // 위키화가 잡은 lock 은 끝나면 푼다
    assert!(!ingest_lock(dir.path()).exists());
}

#[tokio::test]
async fn a_query_is_read_only_rooted_at_the_vault_with_the_prompt_on_stdin_and_no_web_search() {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().to_string_lossy().into_owned();
    collect_with(&engine("args", Profile::Query), dir.path(), "질문").await;
    assert_eq!(
        args_in(dir.path()),
        [
            "exec",
            "--json",
            "--skip-git-repo-check",
            "-s",
            "read-only",
            "-C",
            vault.as_str(),
            "-c",
            "web_search=\"disabled\"",
            "-"
        ]
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("stdin.txt")).unwrap(),
        "질문"
    );
    assert_eq!(
        fs::canonicalize(
            fs::read_to_string(dir.path().join("cwd.txt"))
                .unwrap()
                .trim()
        )
        .unwrap(),
        fs::canonicalize(dir.path()).unwrap()
    );
    assert!(!ingest_lock(dir.path()).exists());
}

#[tokio::test]
async fn ingest_writes_with_git_opened_and_lint_stays_read_only() {
    let dir = tempfile::tempdir().unwrap();
    let mcp = [McpServer {
        name: "docs".into(),
        enabled: true,
        kind: McpKind::Http,
        command: String::new(),
        args: Vec::new(),
        env: Default::default(),
        url: "https://d.example/mcp".into(),
    }];
    let ingest = codex_oneshot(
        fake("args"),
        Profile::Ingest,
        Some("gpt-5.1-codex"),
        &mcp,
        None,
    );
    collect(&ingest, dir.path()).await;
    let args = args_in(dir.path());
    assert_eq!(value_of(&args, "-s").as_deref(), Some("workspace-write"));
    // 작업 브랜치·커밋을 위해 .git 쓰기를 연다
    assert_eq!(
        value_of(&args, "--add-dir"),
        Some(dir.path().join(".git").to_string_lossy().into_owned())
    );
    assert_eq!(value_of(&args, "-m").as_deref(), Some("gpt-5.1-codex"));
    assert!(args.contains(&r#"mcp_servers.docs.url="https://d.example/mcp""#.to_string()));
    assert_eq!(args.last().map(String::as_str), Some("-"));

    collect(&engine("args", Profile::Lint), dir.path()).await;
    let args = args_in(dir.path());
    assert_eq!(value_of(&args, "-s").as_deref(), Some("read-only"));
    assert!(!args.contains(&"--add-dir".to_string()));
}

#[tokio::test]
async fn a_live_ingest_lock_refuses_without_spawning_the_cli() {
    let dir = tempfile::tempdir().unwrap();
    let lock = ingest_lock(dir.path());
    fs::create_dir_all(lock.parent().unwrap()).unwrap();
    fs::write(&lock, format!("{}\n", std::process::id())).unwrap();
    assert_eq!(
        collect(&engine("args", Profile::Ingest), dir.path()).await,
        vec![
            EngineEvent::Fail {
                reason: FailReason::IngestRunning,
                detail: String::new()
            },
            DONE_FAIL
        ]
    );
    assert!(!dir.path().join("args.txt").exists());
    // 읽기 전용 실행은 lock 을 잡지 않으니 위키화 중에도 돈다
    assert_eq!(
        collect(&engine("run", Profile::Query), dir.path())
            .await
            .last(),
        Some(&DONE_OK)
    );
}

#[tokio::test]
async fn ending_without_a_completed_turn_is_not_finished() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("codex");
    fs::write(
        &script,
        "#!/bin/sh\ncat > /dev/null\necho '{\"type\":\"thread.started\",\"thread_id\":\"t\"}'\necho 'not json'\n",
    )
    .unwrap();
    fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let events = collect(
        &codex_oneshot(script, Profile::Query, None, &[], None),
        dir.path(),
    )
    .await;
    assert_eq!(
        events,
        vec![
            EngineEvent::Session { id: "t".into() },
            EngineEvent::Fail {
                reason: FailReason::Unreadable,
                detail: "codex JSON parse failed: not json".into()
            },
            EngineEvent::Fail {
                reason: FailReason::NotFinished,
                detail: "codex ended without completing the turn".into()
            },
            DONE_FAIL
        ]
    );
}

#[tokio::test]
async fn canceling_ends_the_run_and_the_children_it_started() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine("slow", Profile::Query);
    let pid_file = dir.path().join("child.pid");
    let path = dir.path().to_path_buf();
    let (events, ()) = tokio::join!(collect(&engine, &path), async {
        let started = Instant::now();
        while fs::read_to_string(&pid_file).map_or(true, |s| s.trim().is_empty()) {
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "child.pid timeout"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        engine.cancel();
    });
    assert_eq!(
        events.last(),
        Some(&EngineEvent::Done {
            ok: false,
            canceled: true
        })
    );
    let child: i32 = fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let started = Instant::now();
    while is_alive(child) {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "child survived cancel"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
