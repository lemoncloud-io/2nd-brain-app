//! Codex 채팅 세션(AC-21) — 가짜 codex(`test/fixtures/fake-codex/session`, app-server 줄 모양)로 thread 하나에 여러 턴·
//! 턴마다 정하는 sandbox·JSON-RPC 오류 응답·사라진 thread 와 다른 이유의 이어가기 실패·멈춤·시간 제한·압축·그림·프로세스 끝을 본다.
//! 가짜 CLI 가 node 스크립트라 unix 에서만 돈다.
//! ui-hangul-ignore: 테스트 — 가짜 CLI 가 고르는 질문 글
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use doki_chat::codex::{CodexSessionOptions, codex_session_args, open_codex_session};
use doki_chat::service::session_expired;
use doki_chat::{ChatImage, ChatSession, SessionSpec, SessionTurn};
use doki_engine::{EngineEvent, FailReason};
use tokio::sync::mpsc::UnboundedReceiver;

fn fake() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test/fixtures/fake-codex/session/codex")
}

struct Run {
    _tmp: tempfile::TempDir,
    dir: PathBuf,
}

impl Run {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let dir = std::fs::canonicalize(tmp.path()).unwrap();
        Self { _tmp: tmp, dir }
    }

    fn log(&self, name: &str) -> Vec<String> {
        std::fs::read_to_string(self.dir.join(name))
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect()
    }

    fn requests(&self, prefix: &str) -> Vec<String> {
        self.log("request.log")
            .into_iter()
            .filter(|l| l.starts_with(prefix))
            .collect()
    }

    fn spec(&self, resume: Option<&str>, extra: &[(&str, &str)]) -> SessionSpec {
        let mut env: Vec<(String, String)> = [
            ("FAKE_CODEX_SPAWN_LOG", "spawn.log"),
            ("FAKE_CODEX_REQUEST_LOG", "request.log"),
            ("FAKE_CODEX_PID_LOG", "pids.log"),
        ]
        .iter()
        .map(|(k, f)| {
            (
                (*k).to_string(),
                self.dir.join(f).to_string_lossy().into_owned(),
            )
        })
        .collect();
        env.extend(
            extra
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string())),
        );
        SessionSpec {
            engine: "codex".into(),
            cli: fake(),
            vault_dir: self.dir.clone(),
            system: "SYS".into(),
            mcp: Vec::new(),
            user_settings: true,
            model: None,
            effort: None,
            resume: resume.map(str::to_string),
            env,
        }
    }

    fn open(&self, resume: Option<&str>, extra: &[(&str, &str)]) -> Arc<dyn ChatSession> {
        open_codex_session(self.spec(resume, extra), quick())
    }
}

fn quick() -> CodexSessionOptions {
    CodexSessionOptions {
        turn_timeout: Duration::from_secs(20),
        start_timeout: Duration::from_secs(10),
        interrupt_grace: Duration::from_secs(5),
    }
}

fn ask(prompt: &str, readonly: bool) -> SessionTurn {
    SessionTurn {
        prompt: prompt.into(),
        readonly,
        ..SessionTurn::default()
    }
}

async fn next(rx: &mut UnboundedReceiver<EngineEvent>) -> Option<EngineEvent> {
    tokio::time::timeout(Duration::from_secs(10), rx.recv())
        .await
        .expect("event within 10s")
}

/// 끝까지 모은다 — Done 이 마지막 하나이고 그 뒤 채널이 닫혀야 한다
async fn drain(mut rx: UnboundedReceiver<EngineEvent>) -> Vec<EngineEvent> {
    let mut events = Vec::new();
    while let Some(event) = next(&mut rx).await {
        events.push(event);
    }
    let dones = events
        .iter()
        .filter(|e| matches!(e, EngineEvent::Done { .. }))
        .count();
    assert_eq!(dones, 1, "exactly one done: {events:?}");
    assert!(
        matches!(events.last(), Some(EngineEvent::Done { .. })),
        "{events:?}"
    );
    events
}

fn text(events: &[EngineEvent]) -> String {
    events
        .iter()
        .filter_map(|e| match e {
            EngineEvent::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn done(events: &[EngineEvent]) -> (bool, bool) {
    match events.last() {
        Some(EngineEvent::Done { ok, canceled }) => (*ok, *canceled),
        other => panic!("no done: {other:?}"),
    }
}

fn fails(events: &[EngineEvent]) -> Vec<(FailReason, String)> {
    events
        .iter()
        .filter_map(|e| match e {
            EngineEvent::Fail { reason, detail } => Some((*reason, detail.clone())),
            _ => None,
        })
        .collect()
}

fn pid_alive(pid: i32) -> bool {
    nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_ok()
}

async fn wait_gone(pids: &Path) {
    let text = std::fs::read_to_string(pids).unwrap_or_default();
    for pid in text.lines().filter_map(|l| l.trim().parse::<i32>().ok()) {
        for _ in 0..100 {
            if !pid_alive(pid) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(!pid_alive(pid), "codex {pid} still running");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_turns_share_one_thread_in_one_app_server_and_remember() {
    let run = Run::new();
    let s = run.open(None, &[]);
    assert_eq!(text(&drain(s.turn(ask("기억해 사과", false))).await), "OK");
    let second = drain(s.turn(ask("무엇을 기억해", false))).await;
    assert_eq!(text(&second), "사과");
    assert!(second.contains(&EngineEvent::Session {
        id: "thread-fake".into()
    }));
    assert_eq!(done(&second), (true, false));
    let spawned = run.log("spawn.log");
    assert_eq!(spawned.len(), 1);
    assert_eq!(spawned[0], "app-server -c web_search=\"live\"");
    assert_eq!(
        run.requests("thread/"),
        ["thread/start - workspace-write never SYS"]
    );
    assert_eq!(run.requests("turn/start").len(), 2);
    s.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn answer_messages_in_one_turn_are_kept_apart() {
    let run = Run::new();
    let s = run.open(None, &[]);
    // 한 메시지 안의 조각은 이어 붙이고, 다음 메시지는 문단을 나눈다
    let events = drain(s.turn(ask("두 메시지", false))).await;
    assert_eq!(text(&events), "먼저 볼게요.\n\n답은 이것");
    s.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn each_turn_sets_its_own_sandbox_and_model() {
    let run = Run::new();
    let s = run.open(Some("thread-old"), &[]);
    let first = drain(s.turn(ask("안녕", true))).await;
    assert_eq!(text(&first), "답: 안녕 (이어짐)");
    let mut writing = ask("안녕", false);
    writing.model = Some("gpt-x".into());
    drain(s.turn(writing)).await;
    // 앞 턴의 값이 남지 않는다 — 다시 읽기 전용, 모델은 턴이 준 것만
    drain(s.turn(ask("안녕", true))).await;
    let lines: Vec<String> = run
        .log("request.log")
        .into_iter()
        .filter(|l| l.starts_with("thread/") || l.starts_with("turn/"))
        .collect();
    assert_eq!(
        lines,
        [
            "thread/resume thread-old read-only never SYS",
            "turn/start readOnly -",
            "turn/start workspaceWrite gpt-x",
            "turn/start readOnly -",
        ]
    );
    s.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_thread_codex_no_longer_has_reads_as_an_expired_session_and_the_next_turn_starts_fresh() {
    let run = Run::new();
    let s = run.open(Some("gone"), &[]);
    let events = drain(s.turn(ask("안녕", false))).await;
    let failed = fails(&events);
    assert_eq!(failed.len(), 1, "{events:?}");
    assert_eq!(failed[0].0, FailReason::Engine);
    assert!(session_expired(&failed[0].1), "{}", failed[0].1);
    assert_eq!(done(&events), (false, false));
    assert!(text(&events).is_empty(), "an error reply is not an answer");
    assert_eq!(text(&drain(s.turn(ask("다시", false))).await), "답: 다시");
    assert_eq!(
        run.requests("thread/"),
        [
            "thread/resume gone workspace-write never SYS",
            "thread/start - workspace-write never SYS"
        ]
    );
    assert_eq!(run.log("spawn.log").len(), 1, "same process");
    s.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_resume_that_fails_for_another_reason_keeps_the_old_thread_for_the_next_turn() {
    let run = Run::new();
    let s = run.open(Some("thread-old"), &[("FAKE_CODEX_RESUME_FAIL_ONCE", "1")]);
    let first = drain(s.turn(ask("안녕", false))).await;
    let failed = fails(&first);
    assert_eq!(failed.len(), 1, "{first:?}");
    assert_eq!(
        failed[0],
        (FailReason::Engine, "invalid config: model".to_string())
    );
    assert!(!session_expired(&failed[0].1));
    assert_eq!(
        text(&drain(s.turn(ask("다시", false))).await),
        "답: 다시 (이어짐)"
    );
    assert_eq!(
        run.requests("thread/"),
        [
            "thread/resume thread-old workspace-write never SYS",
            "thread/resume thread-old workspace-write never SYS"
        ]
    );
    s.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn codex_without_app_server_asks_for_an_update() {
    let run = Run::new();
    let s = run.open(None, &[("FAKE_CODEX_OLD", "1")]);
    let events = drain(s.turn(ask("안녕", false))).await;
    let failed = fails(&events);
    assert_eq!(failed.len(), 1, "{events:?}");
    assert_eq!(failed[0].0, FailReason::CodexUpdateRequired);
    assert!(
        failed[0].1.contains("unrecognized subcommand"),
        "{}",
        failed[0].1
    );
    assert_eq!(done(&events), (false, false));
    assert!(
        run.log("spawn.log")
            .iter()
            .all(|l| l.starts_with("app-server"))
    );
    assert!(!s.alive());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_codex_that_never_answers_initialize_is_stopped_and_asked_to_update() {
    let run = Run::new();
    let mut options = quick();
    options.start_timeout = Duration::from_millis(300);
    let s = open_codex_session(run.spec(None, &[("FAKE_CODEX_HANG", "1")]), options);
    let events = drain(s.turn(ask("안녕", false))).await;
    assert_eq!(
        fails(&events),
        [(
            FailReason::CodexUpdateRequired,
            "codex did not answer the start request".to_string()
        )]
    );
    assert_eq!(done(&events), (false, false));
    assert!(!s.alive());
    wait_gone(&run.dir.join("pids.log")).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_while_the_thread_is_still_opening_ends_the_turn_at_once() {
    let run = Run::new();
    let s = run.open(None, &[("FAKE_CODEX_HANG", "1")]);
    let rx = s.turn(ask("안녕", false));
    tokio::time::sleep(Duration::from_millis(100)).await;
    s.interrupt();
    assert_eq!(done(&drain(rx).await), (false, true));
    s.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn compaction_reported_only_as_an_item_still_counts_and_ends_the_turn() {
    let run = Run::new();
    let s = run.open(None, &[("FAKE_CODEX_COMPACT_ITEM", "1")]);
    drain(s.turn(ask("기억해 사과", false))).await;
    let events = drain(s.turn(ask("/compact", true))).await;
    let compacted = events
        .iter()
        .filter(|e| **e == EngineEvent::Compacted)
        .count();
    assert_eq!(compacted, 1);
    assert_eq!(done(&events), (true, false));
    s.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn compact_asks_the_thread_to_compact_and_reports_it() {
    let run = Run::new();
    let s = run.open(None, &[]);
    drain(s.turn(ask("기억해 사과", false))).await;
    let mut turn = ask("/compact", true);
    turn.offline = true;
    let events = drain(s.turn(turn)).await;
    assert!(events.contains(&EngineEvent::Compacted));
    assert_eq!(done(&events), (true, false));
    assert!(
        run.log("request.log")
            .contains(&"thread/compact/start".to_string())
    );
    s.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn interrupt_ends_only_the_turn_and_the_thread_answers_the_next_turn() {
    let run = Run::new();
    let s = run.open(None, &[]);
    let mut rx = s.turn(ask("천천히 세어", false));
    let mut events = Vec::new();
    while let Some(event) = next(&mut rx).await {
        if matches!(event, EngineEvent::Text { .. }) {
            s.interrupt();
        }
        events.push(event);
    }
    assert_eq!(done(&events), (false, true));
    assert_eq!(text(&drain(s.turn(ask("안녕", false))).await), "답: 안녕");
    assert_eq!(run.log("spawn.log").len(), 1);
    assert!(run.log("request.log").iter().any(|l| l == "turn/interrupt"));
    s.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn images_go_as_local_files_that_are_removed_after_the_turn() {
    let run = Run::new();
    let s = run.open(None, &[]);
    let mut turn = ask("그림 봐", false);
    turn.images = vec![ChatImage {
        media_type: "image/png".into(),
        data: base64::engine::general_purpose::STANDARD.encode("fake"),
    }];
    let events = drain(s.turn(turn)).await;
    assert_eq!(text(&events), "답: 그림 봐 [image ok]");
    let line = run.requests("turn/start").remove(0);
    let path = line.split(' ').nth(3).expect("image path").to_string();
    assert!(
        path.ends_with("/1.png") && path.contains("doki-image-"),
        "{path}"
    );
    assert!(!Path::new(&path).exists(), "image left behind");
    s.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_turn_shows_its_reason_once() {
    let run = Run::new();
    let s = run.open(None, &[]);
    let events = drain(s.turn(ask("한도 넘겨", false))).await;
    assert_eq!(
        fails(&events),
        [(FailReason::Engine, "usage limit reached".to_string())]
    );
    assert_eq!(done(&events), (false, false));
    s.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_command_shows_as_a_tool_line() {
    let run = Run::new();
    let s = run.open(None, &[]);
    let events = drain(s.turn(ask("명령 실행", false))).await;
    assert!(events.contains(&EngineEvent::Tool {
        name: "command".into(),
        target: "ls wiki".into()
    }));
    s.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_timeout_interrupts_a_silent_turn_and_keeps_the_thread() {
    let run = Run::new();
    let mut options = quick();
    options.turn_timeout = Duration::from_millis(300);
    let s = open_codex_session(run.spec(None, &[]), options);
    let events = drain(s.turn(ask("조용히 있어", false))).await;
    assert_eq!(fails(&events), [(FailReason::TimedOut, String::new())]);
    assert_eq!(done(&events), (false, false));
    assert_eq!(text(&drain(s.turn(ask("안녕", false))).await), "답: 안녕");
    s.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_process_that_dies_mid_turn_ends_the_turn() {
    let run = Run::new();
    let s = run.open(None, &[]);
    drain(s.turn(ask("안녕", false))).await;
    let events = drain(s.turn(ask("죽어", false))).await;
    let failed = fails(&events);
    assert_eq!(failed.len(), 1, "{events:?}");
    assert_eq!(failed[0].0, FailReason::SessionDied);
    assert!(
        failed[0].1.contains("fake codex crashed"),
        "{}",
        failed[0].1
    );
    assert_eq!(done(&events), (false, false));
    assert!(!s.alive());
    let again = drain(s.turn(ask("안녕", false))).await;
    assert_eq!(fails(&again)[0].0, FailReason::SessionDied);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn closing_ends_the_running_turn_and_the_process() {
    let run = Run::new();
    let s = run.open(None, &[]);
    let rx = s.turn(ask("조용히", false));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(s.busy());
    s.close();
    assert_eq!(done(&drain(rx).await), (false, true));
    assert!(!s.alive());
    wait_gone(&run.dir.join("pids.log")).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_busy_session_refuses_a_second_turn() {
    let run = Run::new();
    let s = run.open(None, &[]);
    let first = s.turn(ask("천천히", false));
    let second = drain(s.turn(ask("또", false))).await;
    assert_eq!(fails(&second), [(FailReason::SessionBusy, String::new())]);
    s.interrupt();
    assert_eq!(done(&drain(first).await), (false, true));
    s.close();
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_sent_before_codex_names_the_turn_reaches_it_once_named() {
    let run = Run::new();
    let s = run.open(None, &[("FAKE_CODEX_LATE_TURN_ID", "1")]);
    let rx = s.turn(ask("천천히 세어", false));
    let start = std::time::Instant::now();
    while run.requests("turn/start").is_empty() {
        assert!(start.elapsed() < Duration::from_secs(10));
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // 질문은 갔지만 codex 가 아직 turn id 를 주지 않았다
    s.interrupt();
    let events = drain(rx).await;
    assert_eq!(done(&events), (false, true));
    assert!(
        start.elapsed() < Duration::from_secs(4),
        "the stop waited for the turn to finish on its own"
    );
    assert!(run.log("request.log").iter().any(|l| l == "turn/interrupt"));
    s.close();
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn codex_ending_is_noticed_even_when_a_grandchild_keeps_its_output_open() {
    let run = Run::new();
    let s = run.open(None, &[("FAKE_CODEX_ORPHAN", "1")]);
    drain(s.turn(ask("안녕", false))).await;
    let start = std::time::Instant::now();
    let events = drain(s.turn(ask("죽어", false))).await;
    assert!(
        start.elapsed() < Duration::from_secs(3),
        "the end waited for the grandchild"
    );
    assert_eq!(fails(&events)[0].0, FailReason::SessionDied);
    assert!(!s.alive());
    s.close();
}

#[test]
fn effort_reaches_codex_as_a_config_override() {
    let run = Run::new();
    let plain = run.spec(None, &[]);
    assert!(
        !codex_session_args(&plain)
            .iter()
            .any(|a| a.contains("model_reasoning_effort"))
    );
    let mut high = plain.clone();
    high.effort = Some("xhigh".into());
    let args = codex_session_args(&high);
    let at = args
        .iter()
        .position(|a| a == "model_reasoning_effort=\"xhigh\"")
        .expect("effort override");
    assert_eq!(args[at - 1], "-c");
}
