//! 스파이크 C — doki-engine 이 Claude CLI 와 control protocol(stream-json)로 한 턴을, 도구 승인까지 주고받는가.
//! 가짜 CLI = test/fixtures/fake-claude/control/claude (모양이 틀린 응답·모르는 id 의 응답은 받지 않는다).
//! 실 CLI 는 기록용 한 번 — `DOKI_REAL_CLAUDE=1 cargo test -p doki-engine --test claude_control -- --ignored`.
//! ui-hangul-ignore: 테스트 프롬프트·주석

use std::path::{Path, PathBuf};
use std::time::Duration;

use doki_engine::claude::{ClaudeControl, ClaudeOptions, Decision};
use doki_engine::{EngineError, EngineEvent};
use tokio::sync::mpsc::UnboundedReceiver;

fn fake_cli() -> (PathBuf, Vec<String>) {
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test/fixtures/fake-claude/control/claude");
    if cfg!(windows) {
        ("node".into(), vec![script.display().to_string()])
    } else {
        (script, Vec::new())
    }
}

struct Fake {
    dir: tempfile::TempDir,
}

impl Fake {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn options(&self) -> ClaudeOptions {
        let (cli, args) = fake_cli();
        let mut options = ClaudeOptions::new(cli, self.dir.path());
        options.args = args;
        options.env = vec![
            ("FAKE_CLAUDE_CONTROL_LOG".into(), self.path("control.log")),
            ("FAKE_CLAUDE_PID_LOG".into(), self.path("pid.log")),
        ];
        options
    }

    fn path(&self, name: &str) -> String {
        self.dir.path().join(name).display().to_string()
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.path().join(name)).unwrap_or_default()
    }
}

/// 조건을 만족하는 이벤트까지 모은다 — 시간 안에 안 오면 그동안 받은 것을 보이며 실패한다
async fn until(
    rx: &mut UnboundedReceiver<EngineEvent>,
    stop: impl Fn(&EngineEvent) -> bool,
) -> Vec<EngineEvent> {
    let mut seen = Vec::new();
    loop {
        match tokio::time::timeout(Duration::from_secs(10), rx.recv()).await {
            Ok(Some(event)) => {
                let last = stop(&event);
                seen.push(event);
                if last {
                    return seen;
                }
            }
            Ok(None) => panic!("event channel closed: {seen:?}"),
            Err(_) => panic!("timed out waiting: {seen:?}"),
        }
    }
}

fn is_done(e: &EngineEvent) -> bool {
    matches!(e, EngineEvent::Done { .. })
}

fn is_permission(e: &EngineEvent) -> bool {
    matches!(e, EngineEvent::Permission { .. })
}

fn texts(events: &[EngineEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match e {
            EngineEvent::Text { text } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

async fn started(fake: &Fake) -> (ClaudeControl, UnboundedReceiver<EngineEvent>) {
    let (claude, rx) = ClaudeControl::spawn(fake.options()).unwrap();
    let init = claude.initialize(None).await.unwrap();
    assert_eq!(init["commands"][0]["name"], "compact", "{init}");
    (claude, rx)
}

#[tokio::test]
async fn plain_turn_skips_non_json_lines_and_ends_done() {
    let fake = Fake::new();
    let (claude, mut rx) = started(&fake).await;
    claude.send_user("안녕").await.unwrap();
    let events = until(&mut rx, is_done).await;
    assert!(events.contains(&EngineEvent::Session {
        id: "sess-control".into()
    }));
    assert_eq!(texts(&events), ["답: 안녕"]);
    assert_eq!(
        events.last(),
        Some(&EngineEvent::Done {
            ok: true,
            canceled: false
        })
    );
    claude.shutdown().await.unwrap();
}

#[tokio::test]
async fn can_use_tool_allow_echoes_request_id_and_sdk_shape() {
    let fake = Fake::new();
    let (claude, mut rx) = started(&fake).await;
    claude.send_user("파일 써 줘").await.unwrap();
    let events = until(&mut rx, is_permission).await;
    let Some(EngineEvent::Permission {
        id, tool, target, ..
    }) = events.last().cloned()
    else {
        unreachable!()
    };
    assert_eq!(id, "perm-1");
    assert_eq!(tool, "Write");
    assert!(target.ends_with("notes/a.md"), "{target}");
    assert!(events.contains(&EngineEvent::Tool {
        name: "Write".into(),
        target: target.clone()
    }));
    claude.respond(&id, Decision::Allow).await.unwrap();
    let events = until(&mut rx, is_done).await;
    // 허용은 원래 입력을 updatedInput 으로 돌려준다 — 가짜가 모양을 보고 틀리면 오류 result 로 끝낸다
    let text = texts(&events).join("\n");
    assert!(text.starts_with("허용됨 {"), "{events:?}");
    assert!(text.contains(r#""content":"x""#), "{text}");
    assert_eq!(
        events.last(),
        Some(&EngineEvent::Done {
            ok: true,
            canceled: false
        })
    );
    let log = fake.read("control.log");
    assert!(
        log.contains(r#""request_id":"perm-1""#) && log.contains(r#""toolUseID":"tool-1""#),
        "{log}"
    );
    claude.shutdown().await.unwrap();
}

#[tokio::test]
async fn can_use_tool_deny_carries_the_message() {
    let fake = Fake::new();
    let (claude, mut rx) = started(&fake).await;
    claude.send_user("파일 써 줘").await.unwrap();
    until(&mut rx, is_permission).await;
    claude
        .respond(
            "perm-1",
            Decision::Deny {
                message: "사용자가 거절함".into(),
            },
        )
        .await
        .unwrap();
    let events = until(&mut rx, is_done).await;
    assert_eq!(texts(&events), ["거절됨: 사용자가 거절함"]);
    claude.shutdown().await.unwrap();
}

#[tokio::test]
async fn answering_an_unknown_id_is_an_error_and_the_real_one_still_works() {
    // 틀린 id 로 답을 써 보내면 CLI 는 짝을 못 찾아 영영 기다린다 — 엔진이 쓰기 전에 거절해야 한다
    let fake = Fake::new();
    let (claude, mut rx) = started(&fake).await;
    claude.send_user("파일 써 줘").await.unwrap();
    until(&mut rx, is_permission).await;
    let wrong = claude.respond("perm-999", Decision::Allow).await;
    assert!(
        matches!(&wrong, Err(EngineError::UnknownRequest(id)) if id == "perm-999"),
        "{wrong:?}"
    );
    assert!(!fake.read("control.log").contains("perm-999"));
    claude.respond("perm-1", Decision::Allow).await.unwrap();
    let events = until(&mut rx, is_done).await;
    assert!(matches!(
        events.last(),
        Some(EngineEvent::Done { ok: true, .. })
    ));
    // 한 번 답한 요청에 또 답할 수 없다
    assert!(matches!(
        claude.respond("perm-1", Decision::Allow).await,
        Err(EngineError::UnknownRequest(_))
    ));
    claude.shutdown().await.unwrap();
}

#[tokio::test]
async fn unknown_control_subtype_gets_an_error_response_not_a_panic() {
    let fake = Fake::new();
    let (claude, mut rx) = started(&fake).await;
    claude.send_user("모르는 요청 보내").await.unwrap();
    let events = until(&mut rx, is_done).await;
    assert_eq!(texts(&events), ["오류 받음"], "{events:?}");
    let log = fake.read("control.log");
    assert!(
        log.contains(r#""request_id":"mystery-1""#) && log.contains("mystery_subtype"),
        "{log}"
    );
    claude.shutdown().await.unwrap();
}

#[tokio::test]
async fn cancelled_permission_request_is_dropped() {
    let fake = Fake::new();
    let (claude, mut rx) = started(&fake).await;
    claude.send_user("취소당함").await.unwrap();
    let events = until(&mut rx, is_done).await;
    assert!(events.iter().any(is_permission));
    assert!(matches!(
        claude.respond("perm-1", Decision::Allow).await,
        Err(EngineError::UnknownRequest(_))
    ));
    claude.shutdown().await.unwrap();
}

#[tokio::test]
async fn unanswered_permission_times_out_as_a_failed_turn() {
    let fake = Fake::new();
    let mut options = fake.options();
    options.permission_timeout = Duration::from_millis(300);
    let (claude, mut rx) = ClaudeControl::spawn(options).unwrap();
    claude.initialize(None).await.unwrap();
    claude.send_user("파일 써 줘").await.unwrap();
    let events = until(&mut rx, is_done).await;
    assert!(
        events
            .iter()
            .any(|e| matches!(e, EngineEvent::Error { .. })),
        "{events:?}"
    );
    // 시간 초과는 거절(interrupt)로 CLI 에 알린다 — 응답이 SDK 모양이라 가짜가 받아 턴을 끝낸다
    assert!(
        texts(&events).iter().any(|t| t.starts_with("거절됨")),
        "{events:?}"
    );
    assert!(fake.read("control.log").contains(r#""interrupt":true"#));
    claude.shutdown().await.unwrap();
}

#[tokio::test]
async fn interrupt_ends_the_running_turn_as_canceled() {
    let fake = Fake::new();
    let (claude, mut rx) = started(&fake).await;
    claude.send_user("천천히 세").await.unwrap();
    until(&mut rx, |e| matches!(e, EngineEvent::Text { .. })).await;
    claude.interrupt().await.unwrap();
    let events = until(&mut rx, is_done).await;
    assert_eq!(
        events.last(),
        Some(&EngineEvent::Done {
            ok: false,
            canceled: true
        })
    );
    claude.shutdown().await.unwrap();
}

#[cfg(unix)]
fn pids(fake: &Fake) -> Vec<u32> {
    fake.read("pid.log")
        .lines()
        .filter_map(|l| l.trim_start_matches("child ").parse().ok())
        .collect()
}

#[cfg(unix)]
async fn gone(pid: u32) -> bool {
    // 죽은 손주는 부모를 잃고 init 이 거둘 때까지 좀비로 남는다 — 잠깐 기다리며 본다
    for _ in 0..40 {
        let alive = std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .map(|o| {
                let stat = String::from_utf8_lossy(&o.stdout);
                o.status.success() && !stat.trim().is_empty() && !stat.trim().starts_with('Z')
            })
            .unwrap_or(false);
        if !alive {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

#[cfg(unix)]
#[tokio::test]
async fn shutdown_of_a_stuck_turn_leaves_no_process_behind() {
    // 도는 턴이 있으면 가짜는 입력이 닫혀도 안 끝난다 — 엔진이 죽여야 한다. 도구가 띄운 손주까지
    let fake = Fake::new();
    let (claude, mut rx) = started(&fake).await;
    claude.send_user("손주 띄워").await.unwrap();
    until(&mut rx, |e| matches!(e, EngineEvent::Text { .. })).await;
    let ids = pids(&fake);
    assert_eq!(ids.len(), 2, "{ids:?}");
    let started = std::time::Instant::now();
    claude.shutdown().await.unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    for pid in ids {
        assert!(gone(pid).await, "process {pid} still alive");
    }
    let events = until(&mut rx, is_done).await;
    assert_eq!(
        events.last(),
        Some(&EngineEvent::Done {
            ok: false,
            canceled: true
        })
    );
}

#[cfg(unix)]
#[tokio::test]
async fn dropping_the_session_kills_the_cli() {
    let fake = Fake::new();
    let (claude, mut rx) = started(&fake).await;
    claude.send_user("천천히 세").await.unwrap();
    until(&mut rx, |e| matches!(e, EngineEvent::Text { .. })).await;
    let ids = pids(&fake);
    drop(claude);
    for pid in ids {
        assert!(gone(pid).await, "process {pid} still alive");
    }
    // 열린 턴은 취소로 닫힌다 — 받는 쪽이 Done 없이 끊기지 않는다
    let events = until(&mut rx, is_done).await;
    assert_eq!(
        events.last(),
        Some(&EngineEvent::Done {
            ok: false,
            canceled: true
        })
    );
}

#[tokio::test]
async fn cli_crash_mid_turn_fails_the_turn_with_stderr_and_shuts_down_cleanly() {
    let fake = Fake::new();
    let (claude, mut rx) = started(&fake).await;
    claude.send_user("죽어").await.unwrap();
    let events = until(&mut rx, is_done).await;
    assert!(
        events.iter().any(
            |e| matches!(e, EngineEvent::Error { message } if message.contains("fake claude crashed"))
        ),
        "{events:?}"
    );
    assert_eq!(
        events.last(),
        Some(&EngineEvent::Done {
            ok: false,
            canceled: false
        })
    );
    // 이미 끝난 CLI 를 끄는 것도 오류 없이 — 회수 전에 그룹을 죽이므로 남의 프로세스를 건드리지 않는다
    claude.shutdown().await.unwrap();
    claude.shutdown().await.unwrap();
}

#[tokio::test]
async fn malformed_lines_of_known_types_are_answered_not_dropped() {
    let fake = Fake::new();
    let (claude, mut rx) = started(&fake).await;
    // 모양이 틀린 can_use_tool — 같은 id 로 오류를 받아야 CLI 가 안 멈춘다
    claude.send_user("깨진 요청").await.unwrap();
    let events = until(&mut rx, is_done).await;
    assert_eq!(texts(&events), ["오류 받음"], "{events:?}");
    assert!(!events.iter().any(is_permission));
    // 읽을 수 없는 result — 턴이 Done 없이 멈추지 않고 실패로 끝난다
    claude.send_user("깨진 결과").await.unwrap();
    let events = until(&mut rx, is_done).await;
    assert!(
        events.iter().any(
            |e| matches!(e, EngineEvent::Error { message } if message.contains("unreadable result"))
        ),
        "{events:?}"
    );
    assert_eq!(
        events.last(),
        Some(&EngineEvent::Done {
            ok: false,
            canceled: false
        })
    );
    claude.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_second_result_in_one_turn_does_not_send_a_second_done() {
    let fake = Fake::new();
    let (claude, mut rx) = started(&fake).await;
    claude.send_user("결과 두 번").await.unwrap();
    until(&mut rx, is_done).await;
    // 덧붙은 result 는 열린 턴이 없을 때 읽혀 Done 을 내지 않는다 — 다음 질문을 보내기 전에 그 줄을 읽을 틈을 준다
    // (읽기 전에 다음 턴을 열면 그 result 가 새 턴의 끝으로 읽힌다 — 실제 CLI 는 한 턴에 result 를 한 번만 낸다)
    let extra = tokio::time::timeout(Duration::from_millis(500), async {
        loop {
            match rx.recv().await {
                Some(e) if is_done(&e) => return Some(e),
                Some(_) => continue,
                None => return None,
            }
        }
    })
    .await;
    assert!(extra.is_err(), "a second Done arrived: {extra:?}");
    claude.send_user("안녕").await.unwrap();
    let events = until(&mut rx, is_done).await;
    assert_eq!(texts(&events), ["답: 안녕"], "{events:?}");
    claude.shutdown().await.unwrap();
}

#[tokio::test]
async fn requests_after_the_cli_exits_fail_fast() {
    let fake = Fake::new();
    let (claude, _rx) = started(&fake).await;
    claude.shutdown().await.unwrap();
    let got = tokio::time::timeout(Duration::from_secs(3), claude.interrupt()).await;
    assert!(matches!(got, Ok(Err(EngineError::Closed))), "{got:?}");
    assert!(matches!(
        claude.send_user("안녕").await,
        Err(EngineError::Closed)
    ));
}

/// 실 CLI 기록용 — 로그인된 claude 가 PATH 에 있어야 한다. 짧은 프롬프트 한 번(haiku)이라 비용이 든다
#[tokio::test]
#[ignore = "real claude CLI, run once by hand with DOKI_REAL_CLAUDE=1"]
async fn real_cli_asks_can_use_tool_in_the_sdk_shape() {
    if std::env::var("DOKI_REAL_CLAUDE").is_err() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut options = ClaudeOptions::new(PathBuf::from("claude"), dir.path());
    options.args = [
        "--model",
        "haiku",
        "--setting-sources",
        "project",
        "--strict-mcp-config",
    ]
    .map(String::from)
    .to_vec();
    options.control_timeout = Duration::from_secs(60);
    let (claude, mut rx) = ClaudeControl::spawn(options).unwrap();
    let init = claude.initialize(None).await.unwrap();
    println!(
        "initialize keys: {:?}",
        init.as_object().map(|o| o.keys().collect::<Vec<_>>())
    );
    claude
        .send_user(
            "Use the Write tool to create hello.txt containing the word hi. Do nothing else.",
        )
        .await
        .unwrap();
    let events = until(&mut rx, |e| is_permission(e) || is_done(e)).await;
    println!("{events:#?}");
    let Some(EngineEvent::Permission { id, tool, .. }) = events.last().cloned() else {
        panic!("no can_use_tool: {events:?}")
    };
    assert_eq!(tool, "Write");
    claude
        .respond(
            &id,
            Decision::Deny {
                message: "denied by doki-engine spike".into(),
            },
        )
        .await
        .unwrap();
    let events = until(&mut rx, is_done).await;
    println!("{events:#?}");
    assert!(!Path::new(&dir.path().join("hello.txt")).exists());
    // 허용 경로 — updatedInput 을 실은 답으로 실제 파일이 써진다
    claude
        .send_user("I approve now. Use the Write tool again to create hello.txt containing hi.")
        .await
        .unwrap();
    let events = until(&mut rx, |e| is_permission(e) || is_done(e)).await;
    let Some(EngineEvent::Permission { id, .. }) = events.last().cloned() else {
        panic!("no second can_use_tool: {events:?}")
    };
    claude.respond(&id, Decision::Allow).await.unwrap();
    let events = until(&mut rx, is_done).await;
    println!("{events:#?}");
    assert!(dir.path().join("hello.txt").exists(), "{events:?}");
    claude.shutdown().await.unwrap();
}
