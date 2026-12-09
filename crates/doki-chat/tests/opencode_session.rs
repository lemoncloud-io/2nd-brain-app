//! opencode 채팅 세션 — 가짜 `opencode serve`(test/fixtures/fake-opencode/session/opencode, node HTTP·SSE)로 턴·조각·세션 거르기·
//! 승인 카드·멈춤·실패·죽음·줄기 끊김·끄기를 본다. unix 에서만 돈다. ui-hangul-ignore: 테스트 주석
#![cfg(unix)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use doki_chat::opencode::{
    OpencodeSessionOptions, auto_reply, listening_url, open_opencode_session,
};
use doki_chat::session::{ChatPermissionMode, ChatSession, SessionSpec, SessionTurn};
use doki_engine::process::is_alive;
use doki_engine::{EngineEvent, FailReason};
use serde_json::Value;
use tokio::sync::mpsc::UnboundedReceiver;

fn fake() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test/fixtures/fake-opencode/session/opencode")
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

    fn spec(&self, extra: &[(&str, &str)]) -> SessionSpec {
        let mut env: Vec<(String, String)> = [
            ("FAKE_OPENCODE_SPAWN_LOG", "spawn.log"),
            ("FAKE_OPENCODE_REQUEST_LOG", "request.log"),
            ("FAKE_OPENCODE_PID_LOG", "pids.log"),
        ]
        .iter()
        .map(|(k, f)| {
            (
                (*k).to_string(),
                self.dir.join(f).to_string_lossy().into_owned(),
            )
        })
        .collect();
        env.push(("PATH".into(), std::env::var("PATH").unwrap_or_default()));
        // 사용자 환경의 같은 변수는 갈아 끼운다
        env.push(("OPENCODE_SERVER_PASSWORD".into(), "user".into()));
        env.push(("OPENCODE_DISABLE_PROJECT_CONFIG".into(), "0".into()));
        env.extend(
            extra
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string())),
        );
        SessionSpec {
            engine: "opencode".into(),
            cli: fake(),
            vault_dir: self.dir.clone(),
            system: "SYS".into(),
            mcp: Vec::new(),
            user_settings: true,
            model: Some("opencode/big-pickle".into()),
            effort: None,
            resume: None,
            env,
        }
    }

    fn open(&self) -> Arc<dyn ChatSession> {
        open_opencode_session(self.spec(&[]), OpencodeSessionOptions::default())
    }

    fn log(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.join(name)).unwrap_or_default()
    }

    async fn wait_for(&self, name: &str, needle: &str) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !self.log(name).contains(needle) {
            assert!(Instant::now() < deadline, "{name} never had {needle}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

fn ask(prompt: &str, mode: ChatPermissionMode) -> SessionTurn {
    SessionTurn {
        prompt: prompt.into(),
        mode,
        ..SessionTurn::default()
    }
}

async fn all(mut rx: UnboundedReceiver<EngineEvent>) -> Vec<EngineEvent> {
    let mut out = Vec::new();
    while let Some(event) = tokio::time::timeout(Duration::from_secs(10), rx.recv())
        .await
        .unwrap()
    {
        out.push(event);
    }
    out
}

fn texts(events: &[EngineEvent]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|e| match e {
            EngineEvent::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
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

#[tokio::test]
async fn a_turn_streams_thinking_and_text_from_this_session_only() {
    let run = Run::new();
    let session = run.open();
    let events = all(session.turn(ask("안녕", ChatPermissionMode::Ask))).await;
    let read = run.dir.join("wiki/a.md").to_string_lossy().into_owned();
    assert_eq!(
        events,
        [
            EngineEvent::ThinkingDelta { text: "음".into() },
            EngineEvent::Thinking { text: "음".into() },
            EngineEvent::Tool {
                name: "Read".into(),
                target: read
            },
            EngineEvent::TextDelta { text: "안".into() },
            EngineEvent::TextDelta { text: "녕".into() },
            EngineEvent::Text {
                text: "안녕".into()
            },
            DONE_OK
        ]
    );
    // 같은 서버·같은 opencode 세션으로 다음 턴
    assert_eq!(
        texts(&all(session.turn(ask("안녕", ChatPermissionMode::Ask))).await),
        ["안녕"]
    );
    assert_eq!(run.log("pids.log").lines().count(), 1);
    assert_eq!(run.log("request.log").matches("POST /session ").count(), 1);

    let spawn: Value = serde_json::from_str(run.log("spawn.log").lines().next().unwrap()).unwrap();
    assert_eq!(
        spawn["args"],
        serde_json::json!(["serve", "--port", "0", "--hostname", "127.0.0.1"])
    );
    let password = spawn["password"].as_str().unwrap();
    assert!(password.len() >= 32 && password != "user", "{password}");
    assert_eq!(spawn["noProjectConfig"], "1");
    assert_eq!(
        spawn["config"]["agent"]["doki"]["permission"]["edit"],
        "ask"
    );
    let prompt = run
        .log("request.log")
        .lines()
        .find(|l| l.contains("prompt_async"))
        .unwrap()
        .to_string();
    let body: Value =
        serde_json::from_str(prompt.split_once(' ').unwrap().1.split_once(' ').unwrap().1).unwrap();
    assert_eq!(body["agent"], "doki");
    assert_eq!(body["system"], "SYS");
    assert_eq!(
        body["model"],
        serde_json::json!({"providerID": "opencode", "modelID": "big-pickle"})
    );
    session.close();
}

#[tokio::test]
async fn each_session_gets_its_own_password() {
    let (a, b) = (Run::new(), Run::new());
    let (sa, sb) = (a.open(), b.open());
    all(sa.turn(ask("안녕", ChatPermissionMode::Ask))).await;
    all(sb.turn(ask("안녕", ChatPermissionMode::Ask))).await;
    let pw = |run: &Run| -> String {
        let spawn: Value =
            serde_json::from_str(run.log("spawn.log").lines().next().unwrap()).unwrap();
        spawn["password"].as_str().unwrap().to_string()
    };
    assert_ne!(pw(&a), pw(&b));
    sa.close();
    sb.close();
}

#[tokio::test]
async fn ask_mode_shows_a_card_and_the_answer_reaches_the_server() {
    let run = Run::new();
    let session = run.open();
    for (allow, said) in [(false, "못 썼다"), (true, "썼다")] {
        let mut rx = session.turn(ask("써 줘", ChatPermissionMode::Ask));
        let mut events = Vec::new();
        while let Some(event) = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .unwrap()
        {
            if let EngineEvent::Permission {
                id, tool, target, ..
            } = &event
            {
                assert_eq!(tool, "Edit");
                assert!(target.ends_with("notes.md"), "{target}");
                session.respond(id, allow);
            }
            events.push(event);
        }
        assert_eq!(texts(&events), [said]);
        assert_eq!(events.last(), Some(&DONE_OK));
    }
    let requests = run.log("request.log");
    assert!(requests.contains(r#"{"reply":"reject"}"#), "{requests}");
    assert!(requests.contains(r#"{"reply":"once"}"#), "{requests}");
    session.close();
}

#[tokio::test]
async fn edits_mode_writes_in_the_vault_without_a_card_but_asks_outside_and_readonly_refuses() {
    let run = Run::new();
    let session = run.open();
    let inside = all(session.turn(ask("써 줘", ChatPermissionMode::Edits))).await;
    assert!(
        !inside
            .iter()
            .any(|e| matches!(e, EngineEvent::Permission { .. }))
    );
    assert_eq!(texts(&inside), ["썼다"]);
    let mut rx = session.turn(ask("밖에 써 줘", ChatPermissionMode::Edits));
    let mut carded = false;
    while let Some(event) = tokio::time::timeout(Duration::from_secs(10), rx.recv())
        .await
        .unwrap()
    {
        if let EngineEvent::Permission { id, .. } = &event {
            carded = true;
            session.respond(id, false);
        }
    }
    assert!(carded);
    let readonly = all(session.turn(SessionTurn {
        readonly: true,
        ..ask("써 줘", ChatPermissionMode::All)
    }))
    .await;
    assert!(
        !readonly
            .iter()
            .any(|e| matches!(e, EngineEvent::Permission { .. }))
    );
    assert_eq!(texts(&readonly), ["못 썼다"]);
    assert_eq!(
        auto_reply("bash", ChatPermissionMode::Edits, false, true),
        None
    );
    assert_eq!(
        auto_reply("bash", ChatPermissionMode::All, false, true),
        Some(true)
    );
    session.close();
}

#[tokio::test]
async fn interrupt_aborts_the_session_turn_and_keeps_the_server() {
    let run = Run::new();
    let session = run.open();
    let rx = session.turn(ask("천천히", ChatPermissionMode::Ask));
    run.wait_for("request.log", "prompt_async").await;
    session.interrupt();
    assert_eq!(all(rx).await.last(), Some(&DONE_CANCELED));
    assert!(
        run.log("request.log")
            .contains("POST /session/ses_doki/abort")
    );
    assert!(session.alive() && !session.busy());
    assert_eq!(
        texts(&all(session.turn(ask("안녕", ChatPermissionMode::Ask))).await),
        ["안녕"]
    );
    session.close();
}

#[tokio::test]
async fn stopping_while_a_card_waits_rejects_it() {
    let run = Run::new();
    let session = run.open();
    let mut rx = session.turn(ask("써 줘", ChatPermissionMode::Ask));
    let mut events = Vec::new();
    while let Some(event) = tokio::time::timeout(Duration::from_secs(10), rx.recv())
        .await
        .unwrap()
    {
        let card = matches!(event, EngineEvent::Permission { .. });
        events.push(event);
        if card {
            session.interrupt();
        }
    }
    assert_eq!(events.last(), Some(&DONE_CANCELED), "{events:?}");
    run.wait_for("request.log", r#"{"reply":"reject"}"#).await;
    session.close();
}

#[tokio::test]
async fn a_session_error_fails_the_turn_with_its_message() {
    let run = Run::new();
    let session = run.open();
    let events = all(session.turn(ask("실패", ChatPermissionMode::Ask))).await;
    assert_eq!(
        events,
        [
            EngineEvent::Fail {
                reason: FailReason::Engine,
                detail: "bad key".into()
            },
            DONE_FAIL
        ]
    );
    session.close();
}

#[tokio::test]
async fn a_dying_server_or_a_lost_stream_ends_the_session() {
    for (q, needle) in [("죽어", "boom"), ("끊어", "stream")] {
        let run = Run::new();
        let session = run.open();
        let events = all(session.turn(ask(q, ChatPermissionMode::Ask))).await;
        match &events[..] {
            [
                EngineEvent::Fail {
                    reason: FailReason::SessionDied,
                    detail,
                },
                done,
            ] => {
                assert!(detail.contains(needle), "{q}: {detail}");
                assert_eq!(done, &DONE_FAIL);
            }
            other => panic!("{q}: {other:?}"),
        }
        assert!(!session.alive(), "{q}");
        // 줄기만 끊겨도 서버는 끈다
        let pid: u32 = run.log("pids.log").trim().parse().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while is_alive(pid) && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(!is_alive(pid), "{q}");
    }
}

#[tokio::test]
async fn a_server_that_never_listens_fails_to_start() {
    let run = Run::new();
    let session = open_opencode_session(
        run.spec(&[("FAKE_OPENCODE_SILENT", "1")]),
        OpencodeSessionOptions {
            start_timeout: Duration::from_millis(500),
        },
    );
    let events = all(session.turn(ask("안녕", ChatPermissionMode::Ask))).await;
    assert!(
        matches!(
            &events[..],
            [
                EngineEvent::Fail {
                    reason: FailReason::SessionStartFailed,
                    ..
                },
                DONE_FAIL
            ]
        ),
        "{events:?}"
    );
    session.close();
}

#[tokio::test]
async fn a_slow_start_ends_the_session_so_the_pool_opens_a_new_one() {
    let run = Run::new();
    let session = open_opencode_session(
        run.spec(&[("FAKE_OPENCODE_LISTEN_DELAY", "1500")]),
        OpencodeSessionOptions {
            start_timeout: Duration::from_millis(300),
        },
    );
    let events = all(session.turn(ask("안녕", ChatPermissionMode::Ask))).await;
    assert!(
        matches!(
            &events[..],
            [
                EngineEvent::Fail {
                    reason: FailReason::SessionStartFailed,
                    ..
                },
                DONE_FAIL
            ]
        ),
        "{events:?}"
    );
    // 죽은 세션 — 풀이 버리고 다시 연다. 늦게 뜬 서버는 남지 않는다
    assert!(!session.alive());
    let pid: u32 = run.log("pids.log").trim().parse().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while is_alive(pid) && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!is_alive(pid));
}

#[tokio::test]
async fn closing_kills_the_server_and_ends_a_running_turn() {
    let run = Run::new();
    let session = run.open();
    let rx = session.turn(ask("천천히", ChatPermissionMode::Ask));
    run.wait_for("request.log", "prompt_async").await;
    let pid: u32 = run.log("pids.log").trim().parse().unwrap();
    session.close();
    assert_eq!(all(rx).await.last(), Some(&DONE_CANCELED));
    let deadline = Instant::now() + Duration::from_secs(5);
    while is_alive(pid) && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!is_alive(pid));
}

#[test]
fn only_a_loopback_listening_line_counts() {
    assert_eq!(
        listening_url("opencode server listening on http://127.0.0.1:4096").as_deref(),
        Some("http://127.0.0.1:4096")
    );
    assert_eq!(listening_url("[plugin] loading"), None);
    assert_eq!(
        listening_url("opencode server listening on http://0.0.0.0:4096"),
        None
    );
}
/// 진짜 opencode 로 한 턴 — `DOKI_REAL_OPENCODE=<opencode 경로> cargo test -p doki-chat --test opencode_session -- --ignored`
#[tokio::test]
#[ignore = "real opencode and a signed-in provider"]
async fn a_real_opencode_server_answers_one_turn() {
    let Ok(cli) = std::env::var("DOKI_REAL_OPENCODE") else {
        return;
    };
    let run = Run::new();
    std::fs::write(run.dir.join("apple.md"), "# Apple\n\nApples are red.\n").unwrap();
    let mut spec = run.spec(&[]);
    spec.cli = cli.into();
    spec.system = "Answer in one short sentence.".into();
    let session = open_opencode_session(
        spec,
        OpencodeSessionOptions {
            start_timeout: Duration::from_secs(30),
        },
    );
    let mut rx = session.turn(ask(
        "Read apple.md and tell me its color.",
        ChatPermissionMode::Ask,
    ));
    let mut events = Vec::new();
    while let Some(event) = tokio::time::timeout(Duration::from_secs(120), rx.recv())
        .await
        .unwrap()
    {
        // 모델이 bash 로 읽으려 하면 Ask 모드라 카드가 온다 — 거절하면 읽기 도구로 다시 간다
        if let EngineEvent::Permission { id, .. } = &event {
            session.respond(id, false);
        }
        events.push(event);
    }
    eprintln!("{events:?}");
    assert_eq!(events.last(), Some(&DONE_OK));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, EngineEvent::TextDelta { .. }))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, EngineEvent::Tool { name, .. } if name == "Read"))
    );
    assert!(texts(&events).concat().to_lowercase().contains("red"));
    session.close();
}

#[tokio::test]
async fn effort_goes_as_the_variant_only_when_chosen() {
    let run = Run::new();
    let session = run.open();
    all(session.turn(ask("안녕", ChatPermissionMode::Ask))).await;
    let high = SessionTurn {
        effort: Some("high".into()),
        ..ask("안녕", ChatPermissionMode::Ask)
    };
    assert_eq!(texts(&all(session.turn(high)).await), ["안녕"]);
    let bodies: Vec<Value> = run
        .log("request.log")
        .lines()
        .filter(|l| l.contains("prompt_async"))
        .map(|l| {
            serde_json::from_str(l.split_once(' ').unwrap().1.split_once(' ').unwrap().1).unwrap()
        })
        .collect();
    assert_eq!(bodies.len(), 2);
    assert_eq!(bodies[0].get("variant"), None);
    assert_eq!(bodies[1]["variant"], "high");
    session.close();
}
