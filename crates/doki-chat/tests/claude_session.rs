//! Claude 채팅 세션과 세션 풀(AC-20) — 가짜 claude(`test/fixtures/fake-claude/session`, stream-json 입력 모드)로
//! 읽기 전용 턴의 쓰기 거절(허용 규칙보다 먼저 도는 훅)·쓰는 턴의 승인 카드·닫힐 때 기다리던 턴의 끝·시간 제한·프로세스 하나에 여러 턴을,
//! 가짜 세션으로 풀의 3개·쉬는 시간·LRU·도는 세션 보호를 본다. 가짜 CLI 가 node 스크립트라 unix 에서만 돈다.
//! ui-hangul-ignore: 테스트 — 가짜 CLI 가 고르는 질문 글
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use doki_chat::claude::{
    ClaudeSessionOptions, PromptFile, needs_prompt_file, open_claude_session, prepare_args,
    session_args, session_args_with, with_prompt_file_hint,
};
use doki_chat::pool::{ChatSessions, OpenSession, SessionBase, SessionUse};
use doki_chat::session::{BoxFuture, session_key};
use doki_chat::{
    ChatImage, ChatPermissionMode, ChatSession, ChatSkill, Job, SessionSpec, SessionTurn,
};
use doki_engine::mcp::{McpKind, McpServer};
use doki_engine::{EngineEvent, FailReason};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

fn fake() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test/fixtures/fake-claude/session/claude")
}

fn spec(vault: &Path, env: &[(&str, String)]) -> SessionSpec {
    SessionSpec {
        engine: "claude".into(),
        cli: fake(),
        vault_dir: vault.to_path_buf(),
        system: "app rules".into(),
        mcp: Vec::new(),
        user_settings: true,
        model: None,
        effort: None,
        resume: None,
        env: env
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.clone()))
            .collect(),
    }
}

fn quick() -> ClaudeSessionOptions {
    ClaudeSessionOptions {
        turn_timeout: Duration::from_secs(20),
        interrupt_grace: Duration::from_secs(5),
        control_timeout: Duration::from_secs(10),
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

/// 끝까지 모은다 — Done 이 마지막이고 그 뒤 채널이 닫혀야 한다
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

fn fail(events: &[EngineEvent]) -> Option<(FailReason, String)> {
    events.iter().find_map(|e| match e {
        EngineEvent::Fail { reason, detail } => Some((*reason, detail.clone())),
        _ => None,
    })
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
        assert!(!pid_alive(pid), "claude {pid} still running");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_readonly_turn_refuses_a_write_the_vault_rules_allow() {
    let vault = tempfile::tempdir().unwrap();
    let session = open_claude_session(spec(vault.path(), &[]), quick());
    let events = drain(session.turn(ask("허용 규칙으로 써", true))).await;
    assert_eq!(text(&events), "막힘");
    assert!(!vault.path().join("notes/allowed.md").exists());
    // 쓰는 턴은 훅을 지나 허용 규칙대로 쓴다
    let events = drain(session.turn(ask("허용 규칙으로 써", false))).await;
    assert_eq!(text(&events), "써짐");
    assert!(vault.path().join("notes/allowed.md").exists());
    session.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn readonly_turns_keep_read_tools_web_and_app_mcp_only() {
    let vault = tempfile::tempdir().unwrap();
    let mut with_mcp = spec(vault.path(), &[]);
    with_mcp.mcp = vec![McpServer {
        name: "vault".into(),
        enabled: true,
        kind: McpKind::Http,
        command: String::new(),
        args: Vec::new(),
        env: Default::default(),
        url: "http://127.0.0.1:9/mcp".into(),
    }];
    let session = open_claude_session(with_mcp, quick());
    let mut seen = Vec::new();
    for (prompt, offline) in [
        ("웹 찾아", false),
        ("웹 찾아", true),
        ("도구 mcp__vault__search", false),
        ("도구 mcp__other__write", false),
        ("도구 Bash", false),
        ("도구 Read", true),
    ] {
        let turn = SessionTurn {
            offline,
            ..ask(prompt, true)
        };
        seen.push(text(&drain(session.turn(turn)).await));
    }
    assert_eq!(seen, ["웹 씀", "웹 막힘", "씀", "막힘", "막힘", "씀"]);
    session.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_writing_turn_shows_a_card_and_waits_without_timing_out() {
    let vault = tempfile::tempdir().unwrap();
    let options = ClaudeSessionOptions {
        turn_timeout: Duration::from_millis(300),
        ..quick()
    };
    let session = open_claude_session(spec(vault.path(), &[]), options);
    let mut rx = session.turn(ask("써 줘", false));
    let id = loop {
        match next(&mut rx).await.expect("permission") {
            EngineEvent::Permission {
                id, tool, target, ..
            } => {
                assert_eq!(tool, "Write");
                assert!(target.ends_with("notes/a.md"), "{target}");
                break id;
            }
            EngineEvent::Done { .. } => panic!("ended before the card"),
            _ => {}
        }
    };
    // 사람이 카드를 보는 동안은 시간 제한을 세지 않는다
    tokio::time::sleep(Duration::from_millis(800)).await;
    session.respond(&id, true);
    let rest = drain(rx).await;
    assert_eq!(text(&rest), "허용됨");
    assert_eq!(done(&rest), (true, false));
    let mut rx = session.turn(ask("써 줘", false));
    let id = loop {
        if let Some(EngineEvent::Permission { id, .. }) = next(&mut rx).await {
            break id;
        }
    };
    // 기다리지 않는 id 의 답은 아무 일도 없다
    session.respond("not-asked", true);
    session.respond(&id, false);
    assert_eq!(text(&drain(rx).await), "거절됨");
    session.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_readonly_turn_never_shows_a_card() {
    let vault = tempfile::tempdir().unwrap();
    let session = open_claude_session(spec(vault.path(), &[]), quick());
    let events = drain(session.turn(ask("써 줘", true))).await;
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, EngineEvent::Permission { .. }))
    );
    assert_eq!(text(&events), "거절됨");
    session.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn closing_the_session_ends_a_turn_waiting_for_an_answer() {
    let vault = tempfile::tempdir().unwrap();
    let pids = vault.path().join("pids.log");
    let env = [("FAKE_CLAUDE_PID_LOG", pids.to_string_lossy().into_owned())];
    let session = open_claude_session(spec(vault.path(), &env), quick());
    let mut rx = session.turn(ask("써 줘", false));
    loop {
        if let Some(EngineEvent::Permission { .. }) = next(&mut rx).await {
            break;
        }
    }
    session.close();
    let rest = drain(rx).await;
    assert_eq!(done(&rest), (false, true));
    assert!(!session.busy());
    assert!(!session.alive());
    wait_gone(&pids).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stopping_a_turn_keeps_the_session_for_the_next_one() {
    let vault = tempfile::tempdir().unwrap();
    let session = open_claude_session(spec(vault.path(), &[]), quick());
    let mut rx = session.turn(ask("천천히", true));
    loop {
        if let Some(EngineEvent::Text { .. }) = next(&mut rx).await {
            break;
        }
    }
    session.interrupt();
    assert_eq!(done(&drain(rx).await), (false, true));
    assert!(session.alive());
    let events = drain(session.turn(ask("안녕", true))).await;
    assert_eq!(text(&events), "답: 안녕");
    assert_eq!(done(&events), (true, false));
    session.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn turns_share_one_process_and_its_memory() {
    let vault = tempfile::tempdir().unwrap();
    let spawns = vault.path().join("spawn.log");
    let control = vault.path().join("control.log");
    let env = [
        (
            "FAKE_CLAUDE_SPAWN_LOG",
            spawns.to_string_lossy().into_owned(),
        ),
        (
            "FAKE_CLAUDE_CONTROL_LOG",
            control.to_string_lossy().into_owned(),
        ),
    ];
    let mut opened = spec(vault.path(), &env);
    opened.user_settings = false;
    let session = open_claude_session(opened, quick());
    assert_eq!(
        text(&drain(session.turn(ask("기억해 사과", true))).await),
        "OK"
    );
    let turn = SessionTurn {
        mode: ChatPermissionMode::Edits,
        model: Some("claude-other".into()),
        ..ask("무엇을 기억해", false)
    };
    let events = drain(session.turn(turn)).await;
    assert_eq!(text(&events), "사과");
    assert!(
        events
            .iter()
            .any(|e| matches!(e, EngineEvent::Session { id } if id == "sess-fake"))
    );
    // 읽기 전용 턴은 권한 모드를 기본으로 되돌린다
    drain(session.turn(ask("안녕", true))).await;
    let spawned = std::fs::read_to_string(&spawns).unwrap();
    assert_eq!(spawned.lines().count(), 1, "{spawned}");
    for part in [
        "--setting-sources project,local",
        "--disallowedTools AskUserQuestion,EnterPlanMode,ExitPlanMode",
        "--append-system-prompt app rules",
        "--permission-prompt-tool=stdio",
        "--input-format stream-json",
    ] {
        assert!(spawned.contains(part), "{part} in {spawned}");
    }
    let asked = std::fs::read_to_string(&control).unwrap();
    assert_eq!(
        asked.lines().collect::<Vec<_>>(),
        [
            "initialize",
            "set_permission_mode acceptEdits",
            "set_model claude-other",
            "set_permission_mode default",
        ]
    );
    session.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pasted_images_ride_before_the_question() {
    let vault = tempfile::tempdir().unwrap();
    let session = open_claude_session(spec(vault.path(), &[]), quick());
    let turn = SessionTurn {
        images: vec![ChatImage {
            media_type: "image/png".into(),
            data: "iVBORw0KGgo=".into(),
        }],
        ..ask("이 그림", true)
    };
    assert_eq!(
        text(&drain(session.turn(turn)).await),
        "답: [image image/png] 이 그림"
    );
    session.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crash_fails_the_turn_and_the_session() {
    let vault = tempfile::tempdir().unwrap();
    let session = open_claude_session(spec(vault.path(), &[]), quick());
    assert_eq!(
        text(&drain(session.turn(ask("안녕", true))).await),
        "답: 안녕"
    );
    let events = drain(session.turn(ask("죽어", true))).await;
    let (reason, detail) = fail(&events).expect("fail event");
    assert_eq!(reason, FailReason::SessionDied);
    assert!(detail.contains("fake claude crashed"), "{detail}");
    assert_eq!(done(&events), (false, false));
    assert!(!session.alive());
    let again = drain(session.turn(ask("안녕", true))).await;
    assert_eq!(fail(&again).map(|f| f.0), Some(FailReason::SessionDied));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_old_cli_and_a_lost_resume_fail_to_start_with_the_reason() {
    let vault = tempfile::tempdir().unwrap();
    let env = [("FAKE_CLAUDE_OLD", "1".to_string())];
    let session = open_claude_session(spec(vault.path(), &env), quick());
    let events = drain(session.turn(ask("안녕", true))).await;
    let (reason, detail) = fail(&events).expect("fail event");
    assert_eq!(reason, FailReason::SessionStartFailed);
    assert!(detail.contains("unknown option"), "{detail}");
    let mut gone = spec(vault.path(), &[]);
    gone.resume = Some("gone".into());
    let session = open_claude_session(gone, quick());
    let (reason, detail) = fail(&drain(session.turn(ask("안녕", true))).await).expect("fail");
    assert_eq!(reason, FailReason::SessionStartFailed);
    assert!(detail.contains("No conversation found"), "{detail}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_skill_list_has_user_commands_by_name() {
    let vault = tempfile::tempdir().unwrap();
    let session = open_claude_session(spec(vault.path(), &[]), quick());
    let skills = session.commands().await;
    let names: Vec<&str> = skills.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["pdf2md-ingest", "vault-reach"]);
    assert_eq!(skills[1].description.as_deref(), Some("보관함에서 찾는다"));
    assert_eq!(skills[0].description, None);
    session.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_busy_session_refuses_a_second_turn_and_a_silent_turn_times_out() {
    let vault = tempfile::tempdir().unwrap();
    let options = ClaudeSessionOptions {
        turn_timeout: Duration::from_millis(400),
        ..quick()
    };
    let session = open_claude_session(spec(vault.path(), &[]), options);
    let first = session.turn(ask("조용히", true));
    let second = drain(session.turn(ask("안녕", true))).await;
    assert_eq!(fail(&second).map(|f| f.0), Some(FailReason::SessionBusy));
    let events = drain(first).await;
    assert_eq!(fail(&events).map(|f| f.0), Some(FailReason::TimedOut));
    // 시간 초과는 사람이 누른 멈춤이 아니다
    assert_eq!(done(&events), (false, false));
    assert!(session.alive());
    session.close();
}

// ── 풀 ──────────────────────────────────────────────────────────────

#[derive(Default)]
struct Fake {
    busy: AtomicBool,
    dead: AtomicBool,
    closed: AtomicBool,
    turns: AtomicUsize,
    tx: Mutex<Option<UnboundedSender<EngineEvent>>>,
    /// 턴을 받은 직후, 바빠지기 전에 한 번 돈다 — 풀 잠금 밖의 틈을 재현한다
    before_busy: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Fake {
    /// 도는 턴을 끝낸다 — 바쁨을 먼저 풀고 done 을 보낸 뒤 채널을 닫는다
    fn finish(&self) {
        self.busy.store(false, Ordering::SeqCst);
        if let Some(tx) = self.tx.lock().unwrap().take() {
            let _ = tx.send(EngineEvent::Done {
                ok: true,
                canceled: false,
            });
        }
    }
}

impl ChatSession for Fake {
    fn alive(&self) -> bool {
        !self.dead.load(Ordering::SeqCst) && !self.closed.load(Ordering::SeqCst)
    }
    fn busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }
    fn turn(&self, _turn: SessionTurn) -> UnboundedReceiver<EngineEvent> {
        let (tx, rx) = mpsc::unbounded_channel();
        let hook = self.before_busy.lock().unwrap().take();
        if let Some(hook) = hook {
            hook();
        }
        self.busy.store(true, Ordering::SeqCst);
        self.turns.fetch_add(1, Ordering::SeqCst);
        *self.tx.lock().unwrap() = Some(tx);
        rx
    }
    fn interrupt(&self) {
        self.finish();
    }
    fn respond(&self, _id: &str, _allow: bool) {}
    fn commands(&self) -> BoxFuture<'static, Vec<ChatSkill>> {
        Box::pin(async { Vec::new() })
    }
    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.finish();
    }
}

type Opened = Arc<Mutex<Vec<(PathBuf, Arc<Fake>)>>>;

fn fake_pool(idle: Duration, max: usize) -> (ChatSessions, Opened) {
    let opened: Opened = Arc::default();
    let log = Arc::clone(&opened);
    let open: OpenSession = Arc::new(move |spec: SessionSpec| {
        let fake = Arc::new(Fake::default());
        log.lock()
            .unwrap()
            .push((spec.vault_dir, Arc::clone(&fake)));
        fake as Arc<dyn ChatSession>
    });
    (ChatSessions::with_limits(open, idle, max), opened)
}

fn base() -> SessionBase {
    SessionBase {
        engine: "claude".into(),
        cli: fake(),
        mcp: Vec::new(),
        user_settings: true,
        model: None,
        effort: None,
        env: Vec::new(),
    }
}

fn job(vault: &str) -> Job {
    Job {
        vault_dir: PathBuf::from(vault),
        prompt: "q".into(),
        system: "s".into(),
        ..Job::default()
    }
}

/// 한 턴을 돌리고 끝낸다
async fn run_turn(pool: &ChatSessions, opened: &Opened, id: &str, vault: &str) {
    let engine = pool.engine_for(id, base(), SessionUse::Chat);
    let mut rx = engine.run(job(vault));
    let fake = opened.lock().unwrap().last().unwrap().1.clone();
    let session = opened
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find(|(_, f)| f.busy())
        .map(|(_, f)| Arc::clone(f))
        .unwrap_or(fake);
    session.finish();
    while next(&mut rx).await.is_some() {}
    settle().await;
}

async fn settle() {
    tokio::time::sleep(Duration::from_millis(30)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_pool_keeps_three_and_closes_the_least_recently_used() {
    let (pool, opened) = fake_pool(Duration::from_secs(600), 3);
    for id in ["a", "b", "c"] {
        run_turn(&pool, &opened, id, "/v").await;
    }
    assert_eq!(pool.size(), 3);
    // a 를 다시 쓰면 가장 오래 안 쓴 것은 b 다
    run_turn(&pool, &opened, "a", "/v").await;
    assert_eq!(opened.lock().unwrap().len(), 3, "a reused its process");
    run_turn(&pool, &opened, "d", "/v").await;
    assert_eq!(pool.size(), 3);
    let all = opened.lock().unwrap();
    let closed: Vec<bool> = all
        .iter()
        .map(|(_, f)| f.closed.load(Ordering::SeqCst))
        .collect();
    assert_eq!(closed, [false, true, false, false]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_running_session_is_never_closed_to_make_room() {
    let (pool, opened) = fake_pool(Duration::from_secs(600), 2);
    // a 가 가장 오래됐지만 돌고 있다
    let a = pool.engine_for("a", base(), SessionUse::Chat);
    let mut a_rx = a.run(job("/v"));
    let a_fake = opened.lock().unwrap()[0].1.clone();
    run_turn(&pool, &opened, "b", "/v").await;
    run_turn(&pool, &opened, "c", "/v").await;
    assert!(!a_fake.closed.load(Ordering::SeqCst), "running a was cut");
    assert!(
        opened.lock().unwrap()[1].1.closed.load(Ordering::SeqCst),
        "idle b goes first"
    );
    // 셋 다 돌면 넘친 채로 둔다 — 끝난 뒤 다시 본다
    let d = pool.engine_for("d", base(), SessionUse::Chat);
    let mut d_rx = d.run(job("/v"));
    let c = pool.engine_for("c", base(), SessionUse::Chat);
    let mut c_rx = c.run(job("/v"));
    settle().await;
    assert_eq!(pool.size(), 3);
    a_fake.finish();
    while next(&mut a_rx).await.is_some() {}
    settle().await;
    assert_eq!(pool.size(), 2);
    for (_, fake) in opened.lock().unwrap().iter() {
        fake.finish();
    }
    while next(&mut d_rx).await.is_some() {}
    while next(&mut c_rx).await.is_some() {}
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn idle_sessions_close_after_the_idle_time_but_not_while_running() {
    let (pool, opened) = fake_pool(Duration::from_millis(150), 3);
    run_turn(&pool, &opened, "a", "/v").await;
    let engine = pool.engine_for("b", base(), SessionUse::Chat);
    let mut rx = engine.run(job("/v"));
    tokio::time::sleep(Duration::from_millis(400)).await;
    // a 는 쉬다 꺼졌고 도는 b 는 남는다
    assert_eq!(pool.size(), 1);
    let b = opened.lock().unwrap()[1].1.clone();
    assert!(!b.closed.load(Ordering::SeqCst));
    b.finish();
    while next(&mut rx).await.is_some() {}
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(pool.size(), 0);
    assert!(b.closed.load(Ordering::SeqCst));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_changed_spec_or_a_dead_session_reopens() {
    let (pool, opened) = fake_pool(Duration::from_secs(600), 3);
    run_turn(&pool, &opened, "a", "/v").await;
    run_turn(&pool, &opened, "a", "/v").await;
    assert_eq!(opened.lock().unwrap().len(), 1);
    // 다른 보관함 — 다시 연다
    run_turn(&pool, &opened, "a", "/w").await;
    assert_eq!(opened.lock().unwrap().len(), 2);
    assert!(opened.lock().unwrap()[0].1.closed.load(Ordering::SeqCst));
    opened.lock().unwrap()[1]
        .1
        .dead
        .store(true, Ordering::SeqCst);
    run_turn(&pool, &opened, "a", "/w").await;
    assert_eq!(opened.lock().unwrap().len(), 3);
    assert_eq!(pool.size(), 1);
    // 멈춘 엔진은 다시 돌리지 않는다
    let engine = pool.engine_for("a", base(), SessionUse::Chat);
    engine.cancel();
    let events = drain(engine.run(job("/w"))).await;
    assert_eq!(done(&events), (false, true));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_skill_list_opens_a_spare_that_the_next_conversation_takes() {
    let (pool, opened) = fake_pool(Duration::from_secs(600), 3);
    pool.commands(base(), Path::new("/v"), "s").await;
    assert_eq!(pool.size(), 1);
    pool.commands(base(), Path::new("/v"), "s").await;
    assert_eq!(
        opened.lock().unwrap().len(),
        1,
        "an open session answers the list"
    );
    run_turn(&pool, &opened, "new", "/v").await;
    assert_eq!(opened.lock().unwrap().len(), 1, "the spare was taken");
    assert_eq!(opened.lock().unwrap()[0].1.turns.load(Ordering::SeqCst), 1);
    pool.close_vault(Path::new("/v"));
    assert_eq!(pool.size(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn making_room_never_cuts_a_real_turn_waiting_for_a_card() {
    let vault = tempfile::tempdir().unwrap();
    let dir = vault.path().to_path_buf();
    let open: OpenSession = Arc::new(move |spec: SessionSpec| open_claude_session(spec, quick()));
    let pool = ChatSessions::with_limits(open, Duration::from_secs(600), 1);
    let base = SessionBase {
        engine: "claude".into(),
        cli: fake(),
        mcp: Vec::new(),
        user_settings: true,
        model: None,
        effort: None,
        env: Vec::new(),
    };
    let writer = pool.engine_for("a", base.clone(), SessionUse::Note);
    let mut a = writer.run(Job {
        vault_dir: dir.clone(),
        prompt: "써 줘".into(),
        ..Job::default()
    });
    let id = loop {
        if let Some(EngineEvent::Permission { id, .. }) = next(&mut a).await {
            break id;
        }
    };
    let reader = pool.engine_for("b", base, SessionUse::Chat);
    let b = drain(reader.run(Job {
        vault_dir: dir,
        prompt: "안녕".into(),
        ..Job::default()
    }))
    .await;
    assert_eq!(text(&b), "답: 안녕");
    writer.respond(&id, true);
    let mut rest = Vec::new();
    while let Some(event) = next(&mut a).await {
        rest.push(event);
    }
    assert_eq!(text(&rest), "허용됨");
    settle().await;
    assert_eq!(pool.size(), 1);
    pool.close_all();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_handed_out_is_not_closed_before_its_turn_starts() {
    let (pool, opened) = fake_pool(Duration::from_secs(600), 1);
    run_turn(&pool, &opened, "a", "/v").await;
    let first = opened.lock().unwrap()[0].1.clone();
    // a 의 다음 턴이 세션을 꺼낸 뒤 바빠지기 전에 b 가 자리를 만든다
    let other = pool.clone();
    *first.before_busy.lock().unwrap() = Some(Box::new(move || {
        let engine = other.engine_for("b", base(), SessionUse::Chat);
        drop(engine.run(job("/v")));
    }));
    let engine = pool.engine_for("a", base(), SessionUse::Chat);
    let _rx = engine.run(job("/v"));
    assert!(
        !first.closed.load(Ordering::SeqCst),
        "a turn's session was closed under it"
    );
    assert_eq!(first.turns.load(Ordering::SeqCst), 2);
    first.finish();
    for (_, fake) in opened.lock().unwrap().iter() {
        fake.finish();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_before_the_turn_starts_still_reaches_the_session() {
    let (pool, opened) = fake_pool(Duration::from_secs(600), 3);
    run_turn(&pool, &opened, "a", "/v").await;
    let first = opened.lock().unwrap()[0].1.clone();
    let engine = pool.engine_for("a", base(), SessionUse::Chat);
    let stopper = Arc::clone(&engine);
    // 멈춤이 세션을 쥐기 전에 온다 — 턴을 넘기기 직전에 누른 것으로 재현한다
    *first.before_busy.lock().unwrap() = Some(Box::new(move || stopper.cancel()));
    let mut rx = engine.run(job("/v"));
    let mut events = Vec::new();
    while let Some(event) = next(&mut rx).await {
        events.push(event);
    }
    assert!(!first.busy(), "the stop never reached the turn");
    assert!(events.iter().any(|e| matches!(e, EngineEvent::Done { .. })));
}

#[test]
fn effort_reaches_claude_as_a_flag_and_a_new_effort_reopens_with_resume() {
    let plain = spec(Path::new("/v"), &[]);
    assert!(
        !session_args(&plain)
            .iter()
            .any(|a| a.starts_with("--effort"))
    );
    let mut high = plain.clone();
    high.effort = Some("high".into());
    high.resume = Some("s-1".into());
    let args = session_args(&high);
    assert!(args.contains(&"--effort=high".to_string()), "{args:?}");
    assert!(args.contains(&"--resume=s-1".to_string()), "{args:?}");
    // 단계가 바뀌면 풀이 다시 연다 — 대화는 resume 으로 잇는다
    let mut max = high.clone();
    max.effort = Some("max".into());
    assert_ne!(session_key(&high), session_key(&max));
    assert_ne!(session_key(&plain), session_key(&high));
}

#[test]
fn a_windows_batch_cli_gets_the_multiline_system_prompt_as_a_file() {
    let multi = "규칙 하나\n규칙 둘";
    for cli in ["C:\\npm\\claude.cmd", "C:\\npm\\CLAUDE.BAT"] {
        assert!(needs_prompt_file(Path::new(cli), multi, true), "{cli}");
    }
    // 다른 플랫폼·.exe·한 줄 프롬프트는 그대로 인자로
    assert!(!needs_prompt_file(
        Path::new("C:\\npm\\claude.cmd"),
        multi,
        false
    ));
    assert!(!needs_prompt_file(
        Path::new("C:\\x\\claude.exe"),
        multi,
        true
    ));
    assert!(!needs_prompt_file(
        Path::new("C:\\npm\\claude.cmd"),
        "한 줄",
        true
    ));

    let mut with_system = spec(Path::new("/v"), &[]);
    with_system.system = multi.into();
    // 파일 없이는 기존 인자와 같다
    assert_eq!(
        session_args(&with_system),
        session_args_with(&with_system, None)
    );
    let args = session_args_with(&with_system, Some(Path::new("/t/p.txt")));
    let at = args
        .iter()
        .position(|a| a == "--append-system-prompt-file")
        .unwrap();
    assert_eq!(args[at + 1], "/t/p.txt");
    assert!(
        !args
            .iter()
            .any(|a| a == "--append-system-prompt" || a.contains('\n')),
        "{args:?}"
    );
}

#[test]
fn prompt_file_is_chosen_by_platform_extension_and_newline() {
    let multi = "규칙 하나\n규칙 둘";
    let cases = [
        (true, "C:\\npm\\claude.cmd", multi, true),
        (true, "C:\\npm\\CLAUDE.CMD", multi, true),
        (true, "C:\\npm\\claude.bat", multi, true),
        (true, "C:\\x\\claude.exe", multi, false),
        (true, "C:\\npm\\claude.cmd", "한 줄", false),
        (false, "/n/claude.cmd", multi, false),
        (true, "/n/claude", multi, false),
    ];
    for (windows, cli, system, want_file) in cases {
        let mut s = spec(Path::new("/v"), &[]);
        s.cli = cli.into();
        s.system = system.into();
        let (args, file) = prepare_args(&s, windows);
        assert_eq!(file.is_some(), want_file, "{windows} {cli}");
        if want_file {
            assert!(!args.iter().any(|a| a.contains('\n')), "{args:?}");
        } else {
            assert_eq!(args, session_args(&s), "{windows} {cli}");
        }
    }
}

#[test]
fn prompt_file_holds_the_prompt_is_unique_per_session_and_dies_with_it() {
    let mut s = spec(Path::new("/v"), &[]);
    s.cli = "C:\\npm\\claude.cmd".into();
    s.system = "규칙 하나\n규칙 둘".into();
    let (args, a) = prepare_args(&s, true);
    let (_, b) = prepare_args(&s, true);
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_ne!(a.path(), b.path());
    assert_eq!(std::fs::read_to_string(a.path()).unwrap(), s.system);
    let at = args
        .iter()
        .position(|x| x == "--append-system-prompt-file")
        .unwrap();
    assert_eq!(Path::new(&args[at + 1]), a.path());
    let (pa, pb) = (a.path().to_path_buf(), b.path().to_path_buf());
    drop(a);
    assert!(!pa.exists());
    assert!(pb.exists(), "다른 세션의 파일은 그대로");
    drop(b);
    assert!(!pb.exists());
}

#[test]
fn prompt_file_retries_with_another_name_when_the_name_exists() {
    let dir = tempfile::tempdir().unwrap();
    let seq = AtomicU64::new(0);
    // 첫 번호의 이름을 미리 차지해 둔다
    let taken = dir.path().join(format!(
        "doki-chat-system-prompt-{}-0.txt",
        std::process::id()
    ));
    std::fs::write(&taken, "남의 파일").unwrap();
    let file = PromptFile::write_in(dir.path(), "규칙 하나\n규칙 둘", &seq).unwrap();
    assert_ne!(file.path(), taken);
    assert_eq!(
        std::fs::read_to_string(file.path()).unwrap(),
        "규칙 하나\n규칙 둘"
    );
    assert_eq!(std::fs::read_to_string(&taken).unwrap(), "남의 파일");
    // 세 번 다 겹치면 포기한다(인자로 되돌린다)
    let all = AtomicU64::new(100);
    for n in 100..103 {
        std::fs::write(
            dir.path().join(format!(
                "doki-chat-system-prompt-{}-{n}.txt",
                std::process::id()
            )),
            "",
        )
        .unwrap();
    }
    assert!(PromptFile::write_in(dir.path(), "x\ny", &all).is_none());
}

#[test]
fn an_unknown_prompt_file_option_gets_the_minimum_cli_version_hint() {
    let old = "error: unknown option '--append-system-prompt-file'";
    let hinted = with_prompt_file_hint(old);
    assert!(
        hinted.starts_with(old) && hinted.contains("2.0.33 or later"),
        "{hinted}"
    );
    let other = "error: unknown option '--permission-prompt-tool=stdio'";
    assert_eq!(with_prompt_file_hint(other), other);
}
