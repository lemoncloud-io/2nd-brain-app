//! 하네스 채팅 시험 — 질문 한 건이 답변까지 가는지(답변 이벤트 · 정상 종료 · 엔진 입력 · 소요 시간), 엔진 작업 폴더 = 볼트 루트, 채팅의 권한 인자.
//! 가짜 claude · 임시 폴더만 쓴다(네트워크 · 진짜 Claude 없음). 지표 한 줄은 `harness_env.rs` 와 같은 JSON Lines 이다
//! (`DOKI_HARNESS_RUNS`, 없으면 임시 폴더의 `runs.jsonl`).
//! unix 전용: 켜 둔 채팅 세션 가짜(`fake-claude/e2e/claude` 의 stdio 분기)가 sh + perl 이라 Windows 판 가짜가 없다. ui-hangul-ignore: 테스트 주석
#![cfg(unix)]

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

/// 실행 때의 작업 폴더를 `FAKE_CLAUDE_CWD_LOG` 에 남기고 e2e 가짜로 넘기는 엔진
fn cwd_engine() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test/fixtures/harness/cwd-claude")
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
    for key in ["GIT_CONFIG_GLOBAL", "GIT_CONFIG_SYSTEM"] {
        base.insert(key.into(), empty.to_string_lossy().into_owned());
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
        fs::create_dir_all(data).unwrap();
        fs::write(
            data.join("settings.json"),
            json!({ "claudePath": cwd_engine() }).to_string(),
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
    // 깨지는 경우: 엔진이 낸 답이 화면 이벤트에 없다(스트림이 끊기거나 다른 글로 바뀐다)
    let has_answer = answer == FAKE_ANSWER;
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
