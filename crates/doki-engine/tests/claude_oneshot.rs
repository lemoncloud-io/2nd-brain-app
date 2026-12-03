//! 한 번 도는 Claude 실행 — Electron 판 `engine.test.ts`·`cli-process.test.ts` 사례를 같은 가짜 CLI(`test/fixtures/fake-claude`)로
//! 돌려 같은 EngineEvent 순서와 실패 분류를 낸다(AC-16). 가짜 CLI 가 sh 스크립트라 unix 에서만 돈다.
//! ui-hangul-ignore: 테스트 주석
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use doki_engine::oneshot::{
    Job, OneShot, OneShotSpec, Profile, claude_oneshot, fixed_args, ingest_lock,
};
use doki_engine::stream::StreamParser;
use doki_engine::{EngineEvent, EngineUsage, FailReason};

fn fake(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test/fixtures/fake-claude")
        .join(name)
        .join("claude")
}

fn engine(name: &str) -> OneShot {
    claude_oneshot(fake(name), Profile::Ingest, None, &[], None)
}

async fn collect(engine: &OneShot, dir: &Path) -> Vec<EngineEvent> {
    let mut events = Vec::new();
    let job = Job {
        vault_dir: dir.to_path_buf(),
        prompt: "job".into(),
    };
    engine.run(&job, &mut |e| events.push(e)).await;
    events
}

const DONE_OK: EngineEvent = EngineEvent::Done {
    ok: true,
    canceled: false,
};
const DONE_FAIL: EngineEvent = EngineEvent::Done {
    ok: false,
    canceled: false,
};
const DONE_CANCELED: EngineEvent = EngineEvent::Done {
    ok: false,
    canceled: true,
};

fn is_alive(pid: i32) -> bool {
    nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_ok()
}

async fn wait_for(mut predicate: impl FnMut() -> bool) {
    let started = Instant::now();
    while !predicate() {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "wait_for timeout"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn usage(model: &str, percent: Option<u32>) -> EngineEvent {
    EngineEvent::Usage {
        usage: EngineUsage {
            model: Some(model.into()),
            context_percent: percent,
        },
    }
}

#[tokio::test]
async fn a_recorded_run_becomes_text_tool_and_file_change_events_and_ends_ok() {
    let dir = tempfile::tempdir().unwrap();
    let events = collect(&engine("run"), dir.path()).await;
    assert!(events.contains(&EngineEvent::Tool {
        name: "Bash".into(),
        target: "git status --short".into()
    }));
    assert!(events.contains(&EngineEvent::FileChange {
        path: "/vault/note.md".into()
    }));
    assert!(events.iter().any(|e| matches!(e, EngineEvent::Text { .. })));
    assert_eq!(events.last(), Some(&DONE_OK));
    assert!(!ingest_lock(dir.path()).exists());
}

#[tokio::test]
async fn the_model_and_context_share_come_as_usage_events() {
    let dir = tempfile::tempdir().unwrap();
    let events = collect(&engine("usage"), dir.path()).await;
    assert!(events.contains(&usage("claude-opus-5[1m]", None)));
    // 마지막 요청 2+16+10351+4853 = 15222 ÷ 1000000 = 2%
    assert!(events.contains(&usage("claude-opus-5[1m]", Some(2))));

    let percents: Vec<Option<u32>> = collect(&engine("usage-nowindow"), dir.path())
        .await
        .into_iter()
        .filter_map(|e| match e {
            EngineEvent::Usage { usage } => Some(usage.context_percent),
            _ => None,
        })
        .collect();
    // 창 크기를 모르면 꾸며내지 않는다
    assert_eq!(percents, vec![None, None]);

    let twomodels = collect(&engine("usage-twomodels"), dir.path()).await;
    assert!(
        !twomodels
            .iter()
            .any(|e| matches!(e, EngineEvent::Usage { .. }))
    );

    let compact = collect(&engine("compact"), dir.path()).await;
    assert!(compact.contains(&EngineEvent::Compacted));
    assert!(compact.contains(&usage("claude-opus-5[1m]", Some(15))));
}

#[tokio::test]
async fn a_line_split_across_chunks_is_one_event() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        collect(&engine("chunked"), dir.path()).await,
        vec![
            EngineEvent::Text {
                text: "hello".into()
            },
            DONE_OK
        ]
    );
}

#[tokio::test]
async fn an_unreadable_line_is_skipped_and_the_run_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let events = collect(&engine("badline"), dir.path()).await;
    assert_eq!(
        events[0],
        EngineEvent::Fail {
            reason: FailReason::LineSkipped,
            detail: "not json at all".into()
        }
    );
    assert_eq!(events.last(), Some(&DONE_OK));
}

#[tokio::test]
async fn failures_are_classified_and_the_lock_is_released() {
    let dir = tempfile::tempdir().unwrap();
    // exit≠0 — stderr 를 담은 원문
    let events = collect(&engine("fail"), dir.path()).await;
    assert_eq!(
        events,
        vec![
            EngineEvent::Fail {
                reason: FailReason::Engine,
                detail: "claude exit 3 — boom".into()
            },
            DONE_FAIL
        ]
    );
    assert!(!ingest_lock(dir.path()).exists());
    // result 줄 없이 끝남
    let events = collect(&engine("noresult"), dir.path()).await;
    assert_eq!(
        &events[events.len() - 2..],
        &[
            EngineEvent::Fail {
                reason: FailReason::NotFinished,
                detail: "claude ended without a result line".into()
            },
            DONE_FAIL
        ]
    );
    // 실행 파일이 없음
    let missing = claude_oneshot(
        dir.path().join("missing-claude"),
        Profile::Ingest,
        None,
        &[],
        None,
    );
    let events = collect(&missing, dir.path()).await;
    assert!(matches!(
        &events[0],
        EngineEvent::Fail {
            reason: FailReason::Engine,
            ..
        }
    ));
    assert_eq!(events.last(), Some(&DONE_FAIL));
    assert!(!ingest_lock(dir.path()).exists());
}

#[tokio::test]
async fn a_second_run_on_a_busy_vault_is_refused_and_the_first_keeps_its_lock() {
    let dir = tempfile::tempdir().unwrap();
    let first_engine = Arc::new(engine("slow"));
    let path = dir.path().to_path_buf();
    let running = {
        let e = Arc::clone(&first_engine);
        let p = path.clone();
        tokio::spawn(async move { collect(&e, &p).await })
    };
    wait_for(|| dir.path().join("child.pid").exists()).await;
    let second = collect(&engine("run"), dir.path()).await;
    assert_eq!(
        second,
        vec![
            EngineEvent::Fail {
                reason: FailReason::IngestRunning,
                detail: String::new()
            },
            DONE_FAIL
        ]
    );
    assert!(ingest_lock(dir.path()).exists());
    first_engine.cancel();
    assert_eq!(running.await.unwrap().last(), Some(&DONE_CANCELED));
    assert!(!ingest_lock(dir.path()).exists());
}

#[tokio::test]
async fn the_cli_gets_the_permission_boundary_and_the_prompt_on_stdin() {
    let dir = tempfile::tempdir().unwrap();
    collect(&engine("args"), dir.path()).await;
    let args: Vec<String> = fs::read_to_string(dir.path().join("args.txt"))
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    let value_of = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .map(|i| args[i + 1].clone())
    };
    assert_eq!(args[0], "-p");
    assert!(!args.contains(&"job".to_string()));
    assert_eq!(
        fs::read_to_string(dir.path().join("stdin.txt")).unwrap(),
        "job"
    );
    assert!(args.contains(&"--verbose".to_string()));
    assert_eq!(value_of("--setting-sources").as_deref(), Some("project"));
    assert_eq!(
        value_of("--allowedTools").as_deref(),
        Some("Read,Write,Edit,Glob,Grep,Bash(git:*)")
    );
    assert_eq!(
        value_of("--disallowedTools").as_deref(),
        Some("Bash(git push:*),Bash(git merge:*)")
    );
    assert_eq!(
        value_of("--permission-mode").as_deref(),
        Some("acceptEdits")
    );
    assert!(!args.iter().any(|a| a.contains("permission-prompt-tool")));
}

#[tokio::test]
async fn the_query_profile_is_read_only_and_takes_no_lock() {
    let dir = tempfile::tempdir().unwrap();
    let query = claude_oneshot(fake("args"), Profile::Query, None, &[], None);
    let events = collect(&query, dir.path()).await;
    let args: Vec<String> = fs::read_to_string(dir.path().join("args.txt"))
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(
        args,
        [
            "-p",
            "--output-format",
            "stream-json",
            "--verbose",
            "--setting-sources",
            "project",
            "--allowedTools",
            "Read,Glob,Grep",
            "--disallowedTools",
            "Write,Edit,MultiEdit,NotebookEdit,Bash"
        ]
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("stdin.txt")).unwrap(),
        "job"
    );
    assert!(!ingest_lock(dir.path()).exists());
    assert_eq!(events.last(), Some(&DONE_OK));

    let session = claude_oneshot(fake("query"), Profile::Query, None, &[], None);
    assert!(
        collect(&session, dir.path())
            .await
            .contains(&EngineEvent::Session {
                id: "sess-query-1".into()
            })
    );
}

#[tokio::test]
async fn thinking_is_reported_only_when_it_has_text() {
    let dir = tempfile::tempdir().unwrap();
    let recorded = collect(
        &claude_oneshot(fake("thinking"), Profile::Query, None, &[], None),
        dir.path(),
    )
    .await;
    assert!(
        !recorded
            .iter()
            .any(|e| matches!(e, EngineEvent::Thinking { .. }))
    );
    assert!(recorded.contains(&EngineEvent::Text { text: "410".into() }));
    assert_eq!(recorded.last(), Some(&DONE_OK));
    let filled = collect(
        &claude_oneshot(fake("markdown"), Profile::Query, None, &[], None),
        dir.path(),
    )
    .await;
    assert!(filled.contains(&EngineEvent::Thinking {
        text: "먼저 페이지를 떠올린다".into()
    }));
}

#[tokio::test]
async fn canceling_before_the_start_never_spawns_the_cli() {
    let dir = tempfile::tempdir().unwrap();
    let slow = engine("slow");
    slow.cancel();
    assert_eq!(collect(&slow, dir.path()).await, vec![DONE_CANCELED]);
    assert!(!dir.path().join("child.pid").exists());
    assert!(!ingest_lock(dir.path()).exists());
}

#[tokio::test]
async fn a_dead_owners_lock_is_reclaimed_and_a_live_one_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let lock = ingest_lock(dir.path());
    fs::create_dir_all(lock.parent().unwrap()).unwrap();
    let dead = std::process::Command::new("true").spawn().unwrap();
    let dead_pid = dead.id();
    dead.wait_with_output().unwrap();
    fs::write(&lock, format!("{dead_pid}\n")).unwrap();
    assert_eq!(
        collect(&engine("chunked"), dir.path()).await.last(),
        Some(&DONE_OK)
    );
    assert!(!lock.exists());

    let live = format!("{}\n", std::process::id());
    fs::write(&lock, &live).unwrap();
    assert_eq!(
        collect(&engine("chunked"), dir.path()).await.last(),
        Some(&DONE_FAIL)
    );
    assert_eq!(fs::read_to_string(&lock).unwrap(), live);

    // pid 를 아직 못 적은 막 만든 lock 은 주인이 있는 것으로 — 같은 앱의 두 위키화가 그 틈에 같이 들어가지 않는다
    fs::write(&lock, "").unwrap();
    assert_eq!(
        collect(&engine("chunked"), dir.path()).await.last(),
        Some(&DONE_FAIL)
    );
    assert!(lock.exists());
    // 오래 비어 있던 lock(쓰기 전에 죽은 앱)은 회수한다
    fs::File::options()
        .write(true)
        .open(&lock)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(60))
        .unwrap();
    assert_eq!(
        collect(&engine("chunked"), dir.path()).await.last(),
        Some(&DONE_OK)
    );
    assert!(!lock.exists());
}

#[tokio::test]
async fn canceling_ends_the_run_and_the_grandchildren() {
    let dir = tempfile::tempdir().unwrap();
    let slow = Arc::new(engine("slow"));
    let running = {
        let e = Arc::clone(&slow);
        let p = dir.path().to_path_buf();
        tokio::spawn(async move { collect(&e, &p).await })
    };
    let pid_file = dir.path().join("child.pid");
    wait_for(|| fs::read_to_string(&pid_file).is_ok_and(|t| !t.trim().is_empty())).await;
    let grandchild: i32 = fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(is_alive(grandchild));
    slow.cancel();
    assert_eq!(running.await.unwrap().last(), Some(&DONE_CANCELED));
    wait_for(|| !is_alive(grandchild)).await;
}

fn no_events() -> Box<dyn doki_engine::oneshot::LineParser> {
    Box::new(StreamParser::new())
}

#[tokio::test]
async fn a_cli_that_never_ends_is_cut_at_the_time_limit() {
    let dir = tempfile::tempdir().unwrap();
    let hang = OneShot::new(OneShotSpec {
        name: "test".into(),
        cli: "/bin/sh".into(),
        args: fixed_args(vec!["-c".into(), "sleep 30".into()]),
        env: None,
        lock: false,
        timeout: Duration::from_millis(300),
        no_result_message: "x".into(),
        parser: no_events,
    });
    let started = Instant::now();
    assert_eq!(
        collect(&hang, dir.path()).await,
        vec![
            EngineEvent::Fail {
                reason: FailReason::TimedOut,
                detail: String::new()
            },
            DONE_FAIL
        ]
    );
    assert!(started.elapsed() < Duration::from_secs(5));
}
