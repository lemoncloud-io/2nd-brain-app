//! pi 채팅 세션 — 가짜 `pi --mode rpc`(test/fixtures/fake-pi/session/pi, node)로 턴·조각·승인 카드·멈춤·죽음·끄기를 본다.
//! unix 에서만 돈다. ui-hangul-ignore: 테스트 주석
#![cfg(unix)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use doki_chat::pi::{
    PiSessionOptions, auto_answer, inside_vault, open_pi_session, pi_session_args,
};
use doki_chat::session::{ChatPermissionMode, ChatSession, SessionSpec, SessionTurn};
use doki_engine::process::is_alive;
use doki_engine::{EngineEvent, FailReason};
use tokio::sync::mpsc::UnboundedReceiver;

fn fake() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test/fixtures/fake-pi/session/pi")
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

    fn spec(&self, model: Option<&str>) -> SessionSpec {
        let mut env: Vec<(String, String)> = [
            "FAKE_PI_SPAWN_LOG",
            "FAKE_PI_REQUEST_LOG",
            "FAKE_PI_PID_LOG",
            "FAKE_PI_ENV_LOG",
        ]
        .iter()
        .zip(["spawn.log", "request.log", "pids.log", "env.log"])
        .map(|(k, f)| {
            (
                (*k).to_string(),
                self.dir.join(f).to_string_lossy().into_owned(),
            )
        })
        .collect();
        env.push(("PATH".into(), std::env::var("PATH").unwrap_or_default()));
        SessionSpec {
            engine: "pi".into(),
            cli: fake(),
            vault_dir: self.dir.clone(),
            system: "SYS".into(),
            mcp: Vec::new(),
            user_settings: true,
            model: model.map(str::to_string),
            effort: None,
            resume: None,
            env,
        }
    }

    fn open(&self, model: Option<&str>) -> Arc<dyn ChatSession> {
        open_pi_session(
            self.spec(model),
            PiSessionOptions {
                extension: Some(self.dir.join("doki-pi-extension.ts")),
            },
        )
    }

    /// 가짜 pi 가 로그에 줄을 남길 때까지 — node 가 뜨는 시간은 머신 부하에 따라 다르다
    async fn wait_for(&self, name: &str, needle: &str) {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !self.log(name).contains(needle) {
            assert!(
                std::time::Instant::now() < deadline,
                "{name} never had {needle}"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    fn log(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.join(name)).unwrap_or_default()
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
async fn a_turn_streams_pieces_then_the_answer_and_the_process_stays_open() {
    let run = Run::new();
    let session = run.open(None);
    let first = all(session.turn(ask("안녕", ChatPermissionMode::Ask))).await;
    assert_eq!(
        first,
        [
            EngineEvent::TextDelta { text: "안".into() },
            EngineEvent::TextDelta { text: "녕".into() },
            EngineEvent::Text {
                text: "안녕".into()
            },
            DONE_OK
        ]
    );
    // 같은 프로세스에 다음 턴
    assert_eq!(
        texts(&all(session.turn(ask("안녕", ChatPermissionMode::Ask))).await),
        ["안녕"]
    );
    assert_eq!(run.log("pids.log").lines().count(), 1);

    let args: Vec<String> =
        serde_json::from_str(run.log("spawn.log").lines().next().unwrap()).unwrap();
    let value_of = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .map(|i| args[i + 1].clone())
    };
    assert_eq!(&args[..2], ["--mode", "rpc"]);
    for flag in ["--no-approve", "--no-session", "--no-skills", "--no-mcp"] {
        assert!(args.contains(&flag.to_string()), "{flag}");
    }
    assert_eq!(
        value_of("--tools").as_deref(),
        Some("read,grep,find,ls,write,edit,bash")
    );
    assert_eq!(value_of("--append-system-prompt").as_deref(), Some("SYS"));
    assert!(value_of("-e").unwrap().ends_with("doki-pi-extension.ts"));
    // 확장은 읽기 도구 밖을 묻는다
    let config: serde_json::Value = serde_json::from_str(run.log("env.log").trim()).unwrap();
    assert_eq!(
        config["approve"]["free"],
        serde_json::json!(["read", "grep", "find", "ls"])
    );
    session.close();
}

#[tokio::test]
async fn ask_mode_shows_a_card_and_the_answer_reaches_pi() {
    let run = Run::new();
    let session = run.open(None);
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
                assert_eq!((tool.as_str(), target.as_str()), ("Write", "notes.md"));
                session.respond(id, allow);
            }
            events.push(event);
        }
        assert_eq!(texts(&events), [said]);
        assert_eq!(events.last(), Some(&DONE_OK));
    }
    let requests = run.log("request.log");
    assert!(requests.contains(r#""confirmed":false"#), "{requests}");
    assert!(requests.contains(r#""confirmed":true"#), "{requests}");
    session.close();
}

#[tokio::test]
async fn edits_mode_writes_without_a_card_and_a_readonly_turn_is_refused_without_one() {
    let run = Run::new();
    let session = run.open(None);
    let edits = all(session.turn(ask("써 줘", ChatPermissionMode::Edits))).await;
    assert!(
        !edits
            .iter()
            .any(|e| matches!(e, EngineEvent::Permission { .. }))
    );
    assert_eq!(texts(&edits), ["썼다"]);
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
    // 모드별 답 — 셸은 edits 에서도 묻는다, 모르는 도구는 막는다
    assert_eq!(
        auto_answer("bash", ChatPermissionMode::Edits, false, true),
        None
    );
    assert_eq!(
        auto_answer("bash", ChatPermissionMode::All, false, true),
        Some(true)
    );
    assert_eq!(
        auto_answer("mcp__docs__search", ChatPermissionMode::Ask, false, true),
        None
    );
    assert_eq!(
        auto_answer("spawn_agent", ChatPermissionMode::All, false, true),
        Some(false)
    );
    // 보관함 밖 쓰기는 edits 에서도 카드로 묻는다
    assert_eq!(
        auto_answer("write", ChatPermissionMode::Edits, false, false),
        None
    );
    assert_eq!(
        auto_answer("write", ChatPermissionMode::Edits, false, true),
        Some(true)
    );
    session.close();
}

#[tokio::test]
async fn another_extensions_dialog_is_closed_so_the_turn_ends() {
    let run = Run::new();
    let session = run.open(None);
    let events = all(session.turn(ask("남의 창", ChatPermissionMode::All))).await;
    assert_eq!(texts(&events), ["닫혔다"]);
    session.close();
}

#[tokio::test]
async fn a_failed_answer_fails_the_turn_with_the_provider_message() {
    let run = Run::new();
    let session = run.open(None);
    let events = all(session.turn(ask("실패", ChatPermissionMode::Ask))).await;
    assert_eq!(
        events[events.len() - 2..],
        [
            EngineEvent::Fail {
                reason: FailReason::Engine,
                detail: "rate limited".into()
            },
            DONE_FAIL
        ]
    );
    // 세션은 산다
    assert_eq!(
        texts(&all(session.turn(ask("안녕", ChatPermissionMode::Ask))).await),
        ["안녕"]
    );
    session.close();
}

#[tokio::test]
async fn interrupt_aborts_the_turn_and_keeps_the_process() {
    let run = Run::new();
    let session = run.open(None);
    let rx = session.turn(ask("천천히", ChatPermissionMode::Ask));
    run.wait_for("request.log", r#""type":"prompt""#).await;
    assert!(session.busy());
    session.interrupt();
    assert_eq!(all(rx).await.last(), Some(&DONE_CANCELED));
    assert!(run.log("request.log").contains(r#""type":"abort""#));
    assert!(session.alive() && !session.busy());
    session.close();
}

#[tokio::test]
async fn stopping_while_a_card_waits_refuses_it_and_ends_the_turn() {
    let run = Run::new();
    let session = run.open(None);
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
    assert!(run.log("request.log").contains(r#""confirmed":false"#));
    assert!(session.alive() && !session.busy());
    session.close();
}

#[test]
fn only_paths_inside_the_vault_count_as_vault_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let vault = tmp.path().join("vault");
    std::fs::create_dir_all(vault.join("wiki")).unwrap();
    assert!(inside_vault(&vault, "notes.md"));
    assert!(inside_vault(&vault, "wiki/new/a.md"));
    assert!(inside_vault(
        &vault,
        &vault.join("wiki/a.md").to_string_lossy()
    ));
    assert!(!inside_vault(&vault, "../outside.md"));
    assert!(!inside_vault(&vault, "wiki/../../outside.md"));
    assert!(!inside_vault(&vault, "/etc/hosts"));
    assert!(!inside_vault(&vault, ""));
    // 보관함의 .git 은 안이어도 카드로 묻는다
    std::fs::create_dir_all(vault.join(".git")).unwrap();
    assert!(!inside_vault(&vault, ".git/config"));
    assert!(!inside_vault(&vault, "wiki/../.git/hooks/pre-commit"));
    assert!(!inside_vault(
        &vault,
        &vault.join(".git/config").to_string_lossy()
    ));
    assert!(inside_vault(&vault, "wiki/.gitkeep"));
    // pi 가 제가 풀어 쓰는 꼴 — 홈·절대 경로로 갈 수 있다
    for path in [
        "~",
        "~/.zshrc",
        "~/.pi/agent/extensions/e.ts",
        "@/etc/hosts",
        "@../x",
        "file:///etc/x",
    ] {
        assert!(!inside_vault(&vault, path), "{path}");
    }
    // 보관함 안의 링크로 밖에 쓰는 것도 밖이다
    std::os::unix::fs::symlink(tmp.path(), vault.join("link")).unwrap();
    assert!(!inside_vault(&vault, "link/escape.md"));
}

#[tokio::test]
async fn a_dying_pi_fails_the_turn_with_its_stderr() {
    let run = Run::new();
    let session = run.open(None);
    let events = all(session.turn(ask("죽어", ChatPermissionMode::Ask))).await;
    match &events[events.len() - 2..] {
        [
            EngineEvent::Fail {
                reason: FailReason::SessionDied,
                detail,
            },
            done,
        ] => {
            assert!(detail.contains("boom"), "{detail}");
            assert_eq!(done, &DONE_FAIL);
        }
        other => panic!("{other:?}"),
    }
    assert!(!session.alive());
}

#[tokio::test]
async fn closing_kills_the_process_and_ends_a_running_turn() {
    let run = Run::new();
    let session = run.open(None);
    let rx = session.turn(ask("천천히", ChatPermissionMode::Ask));
    run.wait_for("request.log", r#""type":"prompt""#).await;
    let pid: u32 = run.log("pids.log").trim().parse().unwrap();
    assert!(is_alive(pid));
    session.close();
    assert_eq!(all(rx).await.last(), Some(&DONE_CANCELED));
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while is_alive(pid) && std::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!is_alive(pid));
}

#[tokio::test]
async fn without_the_extension_only_read_tools_are_given() {
    let run = Run::new();
    let session = open_pi_session(run.spec(None), PiSessionOptions::default());
    all(session.turn(ask("안녕", ChatPermissionMode::All))).await;
    let args: Vec<String> =
        serde_json::from_str(run.log("spawn.log").lines().next().unwrap()).unwrap();
    let tools = args[args.iter().position(|a| a == "--tools").unwrap() + 1].clone();
    assert_eq!(tools, "read,grep,find,ls");
    assert!(!args.contains(&"-e".to_string()));
    assert_eq!(run.log("env.log").trim(), "");
    session.close();
}

#[tokio::test]
async fn a_new_model_is_switched_in_the_open_process_and_a_bad_one_fails_the_turn() {
    let run = Run::new();
    let session = run.open(Some("zai/glm-5.3"));
    let same = SessionTurn {
        model: Some("zai/glm-5.3".into()),
        ..ask("안녕", ChatPermissionMode::Ask)
    };
    all(session.turn(same)).await;
    assert!(!run.log("request.log").contains("set_model"));
    let other = SessionTurn {
        model: Some("cursor/claude-4.5-sonnet".into()),
        ..ask("안녕", ChatPermissionMode::Ask)
    };
    assert_eq!(texts(&all(session.turn(other)).await), ["안녕"]);
    assert!(
        run.log("request.log")
            .contains(r#""provider":"cursor","modelId":"claude-4.5-sonnet""#)
    );
    let bad = SessionTurn {
        model: Some("zai/nope".into()),
        ..ask("안녕", ChatPermissionMode::Ask)
    };
    assert_eq!(
        all(session.turn(bad)).await,
        [
            EngineEvent::Fail {
                reason: FailReason::Engine,
                detail: "Model not found: zai/nope".into()
            },
            DONE_FAIL
        ]
    );
    session.close();
}
#[tokio::test]
async fn detected_local_models_reach_pi_only_through_the_extension() {
    let run = Run::new();
    let mut spec = run.spec(Some("ollama/qwen3:4b"));
    let local = doki_engine::local::LocalModels {
        base: "http://127.0.0.1:11434".into(),
        models: vec![doki_engine::local::LocalModel {
            id: "qwen3:4b".into(),
            context: None,
            reasoning: false,
            vision: false,
        }],
    };
    spec.env.push((
        doki_engine::local::LOCAL_MODELS_ENV.into(),
        serde_json::to_string(&local).unwrap(),
    ));
    spec.env.push((
        "FAKE_PI_LOCAL_LOG".into(),
        run.dir.join("local.log").to_string_lossy().into_owned(),
    ));
    let session = open_pi_session(
        spec,
        PiSessionOptions {
            extension: Some(run.dir.join("doki-pi-extension.ts")),
        },
    );
    run.wait_for("local.log", "none").await;
    let config: serde_json::Value =
        serde_json::from_str(run.log("env.log").lines().next().unwrap()).unwrap();
    assert_eq!(config["ollama"]["baseUrl"], "http://127.0.0.1:11434/v1");
    assert_eq!(config["ollama"]["models"][0]["id"], "qwen3:4b");
    session.close();
}

#[tokio::test]
async fn effort_is_set_in_the_open_process_and_default_restores_the_opened_level() {
    let run = Run::new();
    let session = run.open(None);
    let turn = |effort: Option<&str>| SessionTurn {
        effort: effort.map(str::to_string),
        ..ask("안녕", ChatPermissionMode::Ask)
    };
    all(session.turn(turn(None))).await;
    assert!(!run.log("request.log").contains("thinking"));
    assert_eq!(
        texts(&all(session.turn(turn(Some("high")))).await),
        ["안녕"]
    );
    all(session.turn(turn(Some("high")))).await;
    all(session.turn(turn(None))).await;
    let sent: Vec<serde_json::Value> = run
        .log("request.log")
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    let levels: Vec<&str> = sent
        .iter()
        .filter(|m| m["type"] == "set_thinking_level")
        .filter_map(|m| m["level"].as_str())
        .collect();
    // 같은 단계는 다시 보내지 않고, 기본으로 되돌리면 pi 가 처음 연 단계로
    assert_eq!(levels, ["high", "medium"]);
    assert_eq!(sent.iter().filter(|m| m["type"] == "get_state").count(), 1);
    session.close();
}
#[tokio::test]
async fn effort_is_set_again_after_a_model_switch_because_pi_resets_it() {
    let run = Run::new();
    let session = run.open(Some("zai/glm-5.3"));
    let turn = |model: &str| SessionTurn {
        model: Some(model.into()),
        effort: Some("high".into()),
        ..ask("안녕", ChatPermissionMode::Ask)
    };
    all(session.turn(turn("zai/glm-5.3"))).await;
    all(session.turn(turn("cursor/claude-4.5-sonnet"))).await;
    let order: Vec<String> = run
        .log("request.log")
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter_map(|m| m["type"].as_str().map(str::to_string))
        .filter(|t| t == "set_model" || t == "set_thinking_level")
        .collect();
    // 모델이 바뀐 턴은 set_model 먼저, 그 뒤 같은 단계를 다시 보낸다
    assert_eq!(
        order,
        ["set_thinking_level", "set_model", "set_thinking_level"]
    );
    session.close();
}

#[test]
fn pi_system_prompt_goes_as_a_file_path_only_when_given_one() {
    let mut spec = Run::new().spec(None);
    spec.system = "규칙 하나\n규칙 둘".into();
    let at = |args: &[String]| {
        let i = args
            .iter()
            .position(|a| a == "--append-system-prompt")
            .unwrap();
        args[i + 1].clone()
    };
    // 파일 없이는 기존 인자와 같다
    assert_eq!(at(&pi_session_args(&spec, None, None)), spec.system);
    let args = pi_session_args(&spec, None, Some(std::path::Path::new("/t/p.txt")));
    assert_eq!(at(&args), "/t/p.txt");
    assert!(!args.iter().any(|a| a.contains('\n')), "{args:?}");
}
