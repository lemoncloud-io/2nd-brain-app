//! 하네스 채팅 시험 — 질문 한 건이 답변까지 가는지(답변 이벤트 · 정상 종료 · 엔진 입력 · 소요 시간), 엔진 작업 폴더 = 볼트 루트, 채팅의 권한 인자.
//! 가짜 claude · 임시 폴더만 쓴다(네트워크 · 진짜 Claude 없음). 지표 한 줄은 `harness_env.rs` 와 같은 JSON Lines 이다
//! (`DOKI_HARNESS_RUNS`, 없으면 임시 폴더의 `runs.jsonl`).
//! 가짜 엔진: unix 는 `cwd-claude`(sh + perl 인 e2e 가짜의 stdio 분기), Windows 는 `chat-claude.cmd`(node. `fake-claude/session/claude` 를 감싸 작업 폴더 · 인자 · 질문을 남긴다)와
//! `session-claude.cmd` 이다. Windows 는 미검증(CI 로 확인 예정). ui-hangul-ignore: 테스트 주석

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use doki_cli::resolve::Env;
use doki_git::{Git, GitRuntime, host_target};
use doki_lib::{AppInfo, AppState, events, specta_builder};
use doki_settings::SettingsStore;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, WebviewWindow, WebviewWindowBuilder};

type Seen = Arc<Mutex<Vec<(String, Value)>>>;

/// 질문부터 답변 완료까지 허용하는 시간(가짜 엔진은 즉시 답한다)
const ANSWER_LIMIT: Duration = Duration::from_secs(30);

/// 가짜 엔진이 정해진 답으로 말하는 글(`fake-claude/e2e` 의 첫 질문 답)
const FAKE_ANSWER: &str = "볼트에서 찾은 답";

/// 실행 때의 작업 폴더 · 인자 · 질문을 `FAKE_CLAUDE_*_LOG` 에 남기는 엔진 — unix 는 e2e 가짜(「볼트에서 찾은 답」), Windows 는 세션 가짜(「답: <질문>」)로 넘긴다
fn cwd_engine() -> PathBuf {
    let name = if cfg!(windows) {
        "chat-claude.cmd"
    } else {
        "cwd-claude"
    };
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../test/fixtures/harness")
        .join(name)
}

/// 번들 git — 없으면(`fetch-git.mjs` 를 못 돌린 PC) 시스템 git 을 번들 모양 폴더로 이어 쓴다
fn git_runtime(scratch: &Path) -> GitRuntime {
    let bundled = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources/git")
        .join(host_target());
    if let Ok(runtime) = GitRuntime::from_root(&bundled) {
        return runtime;
    }
    let out = |args: &[&str]| {
        let o = std::process::Command::new("git")
            .args(args)
            .output()
            .unwrap();
        String::from_utf8(o.stdout).unwrap().trim().to_string()
    };
    let root = scratch.join("git-root");
    if let Ok(runtime) = GitRuntime::from_root(&root) {
        return runtime;
    }
    fs::create_dir_all(root.join("bin")).unwrap();
    fs::create_dir_all(root.join("libexec")).unwrap();
    let which = out(&["--exec-path"]);
    let bin = PathBuf::from(which.clone())
        .ancestors()
        .find_map(|a| {
            let c = a.join("bin/git");
            c.is_file().then_some(c)
        })
        .unwrap_or_else(|| PathBuf::from("/usr/bin/git"));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(bin, root.join("bin/git")).unwrap();
        std::os::unix::fs::symlink(which, root.join("libexec/git-core")).unwrap();
    }
    // Windows 는 심볼릭 링크(권한)로 번들 모양을 흉내 내지 않는다 — CI 가 `node scripts/fetch-git.mjs` 로 번들 git 을 둔다
    #[cfg(not(unix))]
    let _ = (bin, which);
    GitRuntime::from_root(root)
        .expect("bundled git (run `node scripts/fetch-git.mjs`) or system git")
}

fn new_git(scratch: &Path) -> Git {
    let empty = scratch.join("empty.gitconfig");
    fs::write(&empty, "").unwrap();
    let mut base: BTreeMap<String, String> = std::env::vars().collect();
    base.retain(|k, _| !k.starts_with("GIT_"));
    // Windows: canonicalize 가 만든 `\\?\` 경로를 git 이 설정 파일로 못 읽는다 — 접두를 뗀다
    let empty = empty.to_string_lossy();
    let empty = empty.strip_prefix(r"\\?\").unwrap_or(&empty).to_string();
    for key in ["GIT_CONFIG_GLOBAL", "GIT_CONFIG_SYSTEM"] {
        base.insert(key.into(), empty.clone());
    }
    Git::new(git_runtime(scratch), base.into_iter().collect()).unwrap()
}

/// 엔진 실행 환경의 바탕 — unix 는 최소 PATH, Windows 는 이 프로세스 환경(node · SystemRoot 가 있어야 .cmd 가 돈다. Windows 미검증)
fn base_env(data: &Path) -> Vec<(String, String)> {
    let home = ("HOME".to_string(), data.to_string_lossy().into_owned());
    if cfg!(windows) {
        std::env::vars()
            .filter(|(k, _)| k != "HOME")
            .chain([home])
            .collect()
    } else {
        vec![home, ("PATH".to_string(), "/usr/bin:/bin".to_string())]
    }
}

/// 앱이 만드는 뼈대 보관함(vault-skeleton) — `ipc_review.rs` 와 같다
fn vault(git: &Git, d: &Path) {
    let skeleton = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../resources/vault-kit/projects/doki-app/vault-skeleton");
    doki_vault::create_vault(git, d, &skeleton, None).expect("create vault");
}

struct Harness {
    _app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    events: Seen,
}

impl Harness {
    /// `data` = 앱 데이터 폴더, `pick` = 열 보관함, `extra_env` = 엔진에 넘길 환경변수
    fn new(git: Git, data: &Path, pick: PathBuf, extra_env: &[(&str, &Path)]) -> Self {
        Self::with_engine(cwd_engine(), git, data, pick, extra_env)
    }

    /// `new` 와 같고 엔진(`claudePath`)만 고른다
    fn with_engine(
        engine: PathBuf,
        git: Git,
        data: &Path,
        pick: PathBuf,
        extra_env: &[(&str, &Path)],
    ) -> Self {
        fs::create_dir_all(data).unwrap();
        fs::write(
            data.join("settings.json"),
            json!({ "claudePath": engine }).to_string(),
        )
        .unwrap();
        let env: Env = base_env(data)
            .into_iter()
            .chain(
                extra_env
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string_lossy().into_owned())),
            )
            .collect();
        let events: Seen = Arc::default();
        let sink = Arc::clone(&events);
        let state = AppState::new(
            SettingsStore::new(data),
            AppInfo::current("0"),
            move |e, p| sink.lock().unwrap().push((e.to_string(), p)),
        )
        .with_base_env(env)
        .with_git(Some(git))
        .with_folder_picker(move || Some(pick.clone()));
        let app = mock_builder()
            .manage(state)
            .invoke_handler(specta_builder::<MockRuntime>().invoke_handler())
            .build(mock_context(noop_assets()))
            .expect("mock app");
        let window = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("main window");
        Self {
            _app: app,
            window,
            events,
        }
    }

    fn call(&self, cmd: &str, args: Value) -> Result<Value, Value> {
        get_ipc_response(
            &self.window,
            InvokeRequest {
                cmd: cmd.into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: doki_lib::nav::APP_ORIGIN.parse().unwrap(),
                body: InvokeBody::Json(args),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
        .map(|body| body.deserialize::<Value>().unwrap())
    }

    /// 대화의 `chat:event` 페이로드들
    fn chat(&self, conversation: &str) -> Vec<Value> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, p)| e == events::CHAT_EVENT && p["conversationId"] == conversation)
            .map(|(_, p)| p["event"].clone())
            .collect()
    }

    /// 질문을 보내고 done 이 올 때까지 기다린다 — (대화 이벤트, 질문부터 done 까지 걸린 시간)
    fn ask_and_wait(&self, question: &str) -> (Vec<Value>, Duration) {
        let t = Instant::now();
        let outcome = self
            .call(
                "chat_ask",
                json!({ "question": question, "conversationId": null, "context": null }),
            )
            .unwrap();
        assert_eq!(outcome["status"], "started", "{outcome}");
        let id = outcome["conversationId"].as_str().unwrap().to_string();
        loop {
            let seen = self.chat(&id);
            if seen.iter().any(|e| e["type"] == "done") {
                return (seen, t.elapsed());
            }
            assert!(
                t.elapsed() < ANSWER_LIMIT + Duration::from_secs(5),
                "no done: {seen:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

struct Scratch {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    metrics: PathBuf,
}

fn scratch() -> Scratch {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let metrics = std::env::var_os("DOKI_HARNESS_RUNS")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("runs.jsonl"));
    Scratch {
        _tmp: tmp,
        root,
        metrics,
    }
}

fn metric(s: &Scratch, scenario: &str, started: Instant, at: &str, checks: &[(&str, bool)]) {
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    let line = json!({
        "scenario": scenario,
        "engine": "fake",
        "started_at": at,
        "duration_ms": started.elapsed().as_millis() as u64,
        "tool_calls": null,
        "context_tokens": null,
        "cost_usd": 0,
        "checks_passed": passed,
        "checks_total": checks.len(),
        "commits_added": 0,
        "stopped": "none",
        "stopped_phase": null,
    });
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&s.metrics)
        .unwrap();
    writeln!(f, "{line}").unwrap();
}

/// 임시 볼트를 열고 질문 한 건을 보낸 결과 — 엔진이 남긴 로그 경로를 함께 든다
struct Run {
    s: Scratch,
    vault: PathBuf,
    events: Vec<Value>,
    elapsed: Duration,
    cwd_log: PathBuf,
    prompt_log: PathBuf,
    args_log: PathBuf,
}

fn run_chat(question: &str) -> Run {
    let s = scratch();
    let (data, vault_dir) = (s.root.join("data"), s.root.join("vault"));
    fs::create_dir_all(&vault_dir).unwrap();
    vault(&new_git(&s.root), &vault_dir);
    let (cwd_log, prompt_log, args_log) = (
        s.root.join("engine-cwd.log"),
        s.root.join("engine-prompt.log"),
        s.root.join("engine-args.log"),
    );
    let h = Harness::new(
        new_git(&s.root),
        &data,
        vault_dir.clone(),
        &[
            ("FAKE_CLAUDE_CWD_LOG", &cwd_log),
            ("FAKE_CLAUDE_PROMPT_LOG", &prompt_log),
            ("FAKE_CLAUDE_ARGS_LOG", &args_log),
        ],
    );
    h.call("vault_open", json!({})).unwrap();
    let (events, elapsed) = h.ask_and_wait(question);
    Run {
        s,
        vault: vault_dir,
        events,
        elapsed,
        cwd_log,
        prompt_log,
        args_log,
    }
}

/// 질문 한 건 → 답변 본문이 화면 이벤트로 오고, 정상 종료하고, 엔진 입력에 질문이 있고, 한도 안에 끝난다
#[test]
fn chat_answer_generated() {
    let (t0, at) = (Instant::now(), jiff::Timestamp::now().to_string());
    let question = "하네스 질문 7f3a";
    let r = run_chat(question);

    let answer: String = r
        .events
        .iter()
        .filter(|e| e["type"] == "text")
        .filter_map(|e| e["text"].as_str())
        .collect();
    // 깨지는 경우: 엔진이 낸 답이 화면 이벤트에 없다(스트림이 끊기거나 다른 글로 바뀐다).
    // Windows 의 세션 가짜는 받은 질문을 「답: <질문>」 으로 되돌려 준다 — 엔진이 실제로 받은 글(prompt_log)로 기대 답을 만든다
    let expected = if cfg!(windows) {
        format!(
            "답: {}",
            fs::read_to_string(&r.prompt_log).unwrap_or_default()
        )
    } else {
        FAKE_ANSWER.to_string()
    };
    let has_answer = answer == expected;
    assert!(has_answer, "answer {answer:?} events {:?}", r.events);
    // 깨지는 경우: 대화가 에러 · 취소로 끝난다
    let done_ok = r.events.last() == Some(&json!({"type": "done", "ok": true, "canceled": false}));
    assert!(done_ok, "last: {:?}", r.events.last());
    // 깨지는 경우: 엔진이 받은 입력에 질문이 없다(질문이 안 전해지거나 다른 글로 바뀐다)
    let prompt = fs::read_to_string(&r.prompt_log).unwrap_or_default();
    let engine_got_question = prompt.contains(question);
    assert!(engine_got_question, "engine prompt {prompt:?}");
    // 깨지는 경우: 답변이 한도(30초)보다 늦게 끝난다
    let in_time = r.elapsed <= ANSWER_LIMIT;
    assert!(in_time, "took {:?}", r.elapsed);
    metric(
        &r.s,
        "CHAT1-answer",
        t0,
        &at,
        &[
            ("answer event = engine answer", has_answer),
            ("done ok, not canceled", done_ok),
            ("engine input has question", engine_got_question),
            ("within limit", in_time),
        ],
    );
}

/// 채팅 경로에서 엔진 프로세스의 작업 폴더가 볼트 루트다
#[test]
fn chat_engine_cwd_is_vault_root() {
    let (t0, at) = (Instant::now(), jiff::Timestamp::now().to_string());
    let r = run_chat("작업 폴더 질문");
    let seen = fs::read_to_string(&r.cwd_log).unwrap_or_default();
    let cwds: Vec<PathBuf> = seen.lines().map(|l| fs::canonicalize(l).unwrap()).collect();
    // 깨지는 경우: 채팅 때 엔진이 한 번도 안 돌았다(가짜 엔진이 안 불렸다)
    let ran = !cwds.is_empty();
    assert!(ran, "engine never ran");
    // 깨지는 경우: 엔진이 볼트 루트가 아닌 폴더(앱 실행 폴더 · 데이터 폴더 · 임시 폴더)에서 돈다
    let at_root = cwds.iter().all(|c| *c == r.vault);
    assert!(at_root, "engine cwd {cwds:?} != vault {:?}", r.vault);
    metric(
        &r.s,
        "CHAT2-cwd",
        t0,
        &at,
        &[("engine ran", ran), ("cwd is vault root", at_root)],
    );
}

/// 채팅 세션 인자 — 권한 모드가 default 이고 모두 허용(`bypassPermissions`)으로 바로 시작하지 않는다.
/// 그러므로 허용 규칙 밖 도구는 승인 카드를 거친다(가짜 엔진은 승인을 요구하지 않아 그 동작은 시험하지 못한다)
#[test]
fn chat_permission_args() {
    let (t0, at) = (Instant::now(), jiff::Timestamp::now().to_string());
    let r = run_chat("권한 인자 질문");
    let args = fs::read_to_string(&r.args_log).unwrap_or_default();
    // 세션 실행 한 줄(상태 확인 --version · auth 줄은 뺀다)
    let session = args
        .lines()
        .find(|l| l.contains("--input-format"))
        .unwrap_or_default();
    // 깨지는 경우: 채팅 세션이 안 떴다
    let started = !session.is_empty();
    assert!(started, "no session line in {args:?}");
    // 깨지는 경우: 채팅이 default 가 아닌 권한 모드로 시작한다(승인 없이 쓰기 · 실행이 열린다)
    let default_mode = session.contains("--permission-mode default");
    assert!(default_mode, "{session}");
    // 깨지는 경우: 채팅이 승인 건너뛰기 모드로 시작한다
    let no_bypass = !session.contains("--permission-mode bypassPermissions")
        && !session.contains("--dangerously-skip-permissions");
    assert!(no_bypass, "{session}");
    metric(
        &r.s,
        "CHAT3-permission",
        t0,
        &at,
        &[
            ("session started", started),
            ("mode default", default_mode),
            ("no bypass", no_bypass),
        ],
    );
}

/// 질문을 보내고 권한 카드(`permission` 이벤트)마다 `answer` 로 답하며 done 까지 기다린다 — (대화 이벤트, 답한 요청 id들)
fn ask_answering(h: &Harness, question: &str, answer: &str) -> (Vec<Value>, Vec<String>) {
    let outcome = h
        .call(
            "chat_ask",
            json!({ "question": question, "conversationId": null, "context": null }),
        )
        .unwrap();
    assert_eq!(outcome["status"], "started", "{outcome}");
    let id = outcome["conversationId"].as_str().unwrap().to_string();
    let t = Instant::now();
    let mut answered: Vec<String> = Vec::new();
    loop {
        let seen = h.chat(&id);
        for e in seen.iter().filter(|e| e["type"] == "permission") {
            let req = e["id"].as_str().unwrap().to_string();
            if answered.contains(&req) {
                continue;
            }
            h.call(
                "chat_answer_permission",
                json!({ "conversationId": id, "requestId": req, "answer": answer }),
            )
            .unwrap();
            answered.push(req);
        }
        if seen.iter().any(|e| e["type"] == "done") {
            return (seen, answered);
        }
        assert!(t.elapsed() < ANSWER_LIMIT, "no done: {seen:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// 승인 카드를 내는 가짜 엔진(`fake-claude/session`, node 스크립트라 PATH 를 이 프로세스 것으로 넘긴다. Windows 는 `.cmd` 감싸개 + 이 프로세스 환경 전체)으로 앱을 띄운다
fn permission_harness(s: &Scratch, pick: &Path) -> Harness {
    let path = PathBuf::from(std::env::var_os("PATH").unwrap_or_default());
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test/fixtures");
    let (engine, extra): (PathBuf, Vec<(&str, &Path)>) = if cfg!(windows) {
        (fixtures.join("harness/session-claude.cmd"), vec![])
    } else {
        (
            fixtures.join("fake-claude/session/claude"),
            vec![("PATH", path.as_path())],
        )
    };
    Harness::with_engine(
        engine,
        new_git(&s.root),
        &s.root.join("data"),
        pick.to_path_buf(),
        &extra,
    )
}

/// 가짜 엔진이 쓰기 도구를 요청하게 하는 질문(`fake-claude/session` 의 「써 줘」 분기). 요청 대상은 `<볼트>/notes/a.md`
const WRITE_QUESTION: &str = "notes 에 파일 하나 써 줘";

fn permission_events(events: &[Value]) -> Vec<&Value> {
    events
        .iter()
        .filter(|e| e["type"] == "permission")
        .collect()
}

fn answer_text(events: &[Value]) -> String {
    events
        .iter()
        .filter(|e| e["type"] == "text")
        .filter_map(|e| e["text"].as_str())
        .collect()
}

/// 볼트의 git 상태 — HEAD 와 작업 폴더 변경 목록
fn git_state(vault: &Path) -> String {
    let git = |args: &[&str]| {
        let o = std::process::Command::new("git")
            .arg("-C")
            .arg(vault)
            .args(args)
            .output()
            .unwrap();
        String::from_utf8(o.stdout).unwrap()
    };
    format!(
        "{}{}",
        git(&["rev-parse", "HEAD"]),
        git(&["status", "--porcelain"])
    )
}

/// 뼈대 보관함 + git 이 붙은 앱 = 노트 쓰기 턴이 되는 조건(`pool.rs:389` · `service.rs:370-377`) — 질문이 쓰기 도구를 요청하면 권한 카드가 온다
fn write_turn_vault() -> (Scratch, PathBuf, Harness) {
    let s = scratch();
    let vault_dir = s.root.join("vault");
    fs::create_dir_all(&vault_dir).unwrap();
    vault(&new_git(&s.root), &vault_dir);
    let h = permission_harness(&s, &vault_dir);
    h.call("vault_open", json!({})).unwrap();
    (s, vault_dir, h)
}

/// 쓰기 질문 + allow → 카드가 1회 이상 오고 도구가 Write 이며, 허용 답이 엔진에 닿아 턴이 정상 종료한다.
/// 가짜 엔진은 허용돼도 파일을 쓰지 않고 「허용됨」만 말한다(파일 생성은 진짜 엔진 몫이라 여기서 보지 못한다)
#[test]
fn chat_permission_card_on_write_allow() {
    let (t0, at) = (Instant::now(), jiff::Timestamp::now().to_string());
    let (s, _vault, h) = write_turn_vault();
    let (events, answered) = ask_answering(&h, WRITE_QUESTION, "allow");

    let cards = permission_events(&events);
    // 깨지는 경우: 노트 쓰기 턴이 아니어서(읽기 전용으로 내려가) 카드가 안 온다
    let has_card = !cards.is_empty() && cards.len() == answered.len();
    assert!(has_card, "cards {cards:?} events {events:?}");
    // 깨지는 경우: 카드의 도구가 Write 가 아니다
    let is_write = cards.iter().all(|c| c["tool"] == "Write");
    assert!(is_write, "{cards:?}");
    // 깨지는 경우: allow 답이 엔진에 안 닿거나 deny 로 바뀐다
    let allowed = answer_text(&events).contains("허용됨");
    assert!(allowed, "{events:?}");
    // 깨지는 경우: 턴이 에러 · 취소로 끝난다
    let done_ok = events.last() == Some(&json!({"type": "done", "ok": true, "canceled": false}));
    assert!(done_ok, "last: {:?}", events.last());
    metric(
        &s,
        "CHAT4-permission-allow",
        t0,
        &at,
        &[
            ("card shown", has_card),
            ("tool is Write", is_write),
            ("allow reached engine", allowed),
            ("done ok", done_ok),
        ],
    );
}

/// 쓰기 질문 + deny → 턴이 종료하고, 파일이 없고, 볼트의 git 상태가 질문 전과 같다
#[test]
fn chat_permission_card_on_write_deny() {
    let (t0, at) = (Instant::now(), jiff::Timestamp::now().to_string());
    let (s, vault_dir, h) = write_turn_vault();
    let before = git_state(&vault_dir);
    let (events, answered) = ask_answering(&h, WRITE_QUESTION, "deny");

    // 깨지는 경우: 카드가 안 온다(읽기 전용으로 내려갔거나 권한 경로가 끊겼다)
    let has_card = !permission_events(&events).is_empty() && !answered.is_empty();
    assert!(has_card, "{events:?}");
    // 깨지는 경우: deny 답이 엔진에 안 닿거나 allow 로 바뀐다
    let denied = answer_text(&events).contains("거절됨");
    assert!(denied, "{events:?}");
    // 깨지는 경우: 턴이 에러 · 취소로 끝난다
    let done_ok = events.last() == Some(&json!({"type": "done", "ok": true, "canceled": false}));
    assert!(done_ok, "last: {:?}", events.last());
    // 깨지는 경우: 거절했는데 파일이 생긴다
    let no_file = !vault_dir.join("notes/a.md").exists();
    assert!(no_file, "notes/a.md exists");
    // 깨지는 경우: 거절했는데 볼트의 git 상태(HEAD · 변경 목록)가 바뀐다
    let git_same = git_state(&vault_dir) == before;
    assert!(
        git_same,
        "before {before:?} after {:?}",
        git_state(&vault_dir)
    );
    metric(
        &s,
        "CHAT5-permission-deny",
        t0,
        &at,
        &[
            ("card shown", has_card),
            ("deny reached engine", denied),
            ("done ok", done_ok),
            ("no file", no_file),
            ("git state same", git_same),
        ],
    );
}

/// 읽기 전용 턴(`Full` 이 아닌 보관함이라 `prepare` 가 거절 → `Chat`)에서 같은 쓰기 질문 → 카드 0회, 앱이 자동 거절하고 파일이 없다
#[test]
fn chat_readonly_question_has_no_permission_card() {
    let (t0, at) = (Instant::now(), jiff::Timestamp::now().to_string());
    let s = scratch();
    let vault_dir = s.root.join("vault");
    fs::create_dir_all(vault_dir.join("wiki")).unwrap();
    fs::write(vault_dir.join("wiki/a.md"), "# A\n").unwrap();
    let h = permission_harness(&s, &vault_dir);
    h.call("vault_open", json!({})).unwrap();
    let (events, _) = ask_answering(&h, WRITE_QUESTION, "allow");

    // 깨지는 경우: 읽기 전용 턴인데 카드가 화면까지 온다(자동 답변이 깨진다)
    let no_card = permission_events(&events).is_empty();
    assert!(no_card, "{events:?}");
    // 깨지는 경우: 앱이 쓰기 요청을 거절하지 않고 통과시킨다
    let auto_denied = answer_text(&events).contains("거절됨");
    assert!(auto_denied, "{events:?}");
    // 깨지는 경우: 파일이 생긴다
    let no_file = !vault_dir.join("notes/a.md").exists();
    assert!(no_file, "notes/a.md exists");
    metric(
        &s,
        "CHAT6-readonly-no-card",
        t0,
        &at,
        &[
            ("no card", no_card),
            ("auto denied", auto_denied),
            ("no file", no_file),
        ],
    );
}
