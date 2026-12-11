//! 하네스 S01a — 클리핑 한 건을 가짜 claude 로 위키화 → 검증 → 확정까지 창 없이 돌고, 지표 한 줄을
//! JSON Lines 로 덧붙인다(`DOKI_HARNESS_RUNS`, 없으면 임시 폴더의 `runs.jsonl`). `ipc_wikify.rs` 와 같은 방식이다.
//! 시간 한도는 `DOKI_HARNESS_TIME_LIMIT_MS`(기본 600000) — 넘으면 취소하고 `stopped:"time"` 줄을 남긴 뒤 실패한다.
//! 가짜 엔진은 unix 에서 sh 스크립트, Windows 에서 node 스크립트(`harness/fake-engine.mjs`) + .cmd 이다(Windows 는 미검증, CI 로 확인 예정). ui-hangul-ignore: 테스트 주석

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use doki_cli::resolve::Env;
use doki_git::{Git, GitRuntime, host_target};
use doki_lib::{AppInfo, AppState, events, specta_builder};
use doki_settings::SettingsStore;
use doki_verify::{VerifyLane, VerifyOutcome, verify_vault};
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, WebviewWindow, WebviewWindowBuilder};

type Seen = Arc<Mutex<Vec<(String, Value)>>>;

fn fake_e2e() -> PathBuf {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test/fixtures");
    // Windows 는 sh 가짜 대신 node 판(`harness/fake-engine.mjs`)의 .cmd 진입점
    if cfg!(windows) {
        base.join("harness/e2e-claude.cmd")
    } else {
        base.join("fake-claude/e2e/claude")
    }
}

/// 위키 초안만 5초 늦는 가짜 — 한도 시험이 끊김을 볼 수 있게 한다
fn slow_engine() -> PathBuf {
    let name = if cfg!(windows) {
        "slow-claude.cmd"
    } else {
        "slow-claude"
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
    // Windows: canonicalize 가 만든 `\\?\` 경로를 git 이 설정 파일로 못 읽는다("unknown error occurred while reading the configuration files") — 접두를 뗀다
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
    // 실패 원인(git 의 stderr)은 doki-vault 가 stderr 로 찍는다 — 여기서는 입력이 있는지만 덧붙인다
    doki_vault::create_vault(git, d, &skeleton, None).unwrap_or_else(|e| {
        panic!(
            "create vault: {e:?} (skeleton dir={}, target dir={})",
            skeleton.is_dir(),
            d.is_dir()
        )
    });
}

struct Harness {
    _app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    events: Seen,
}

impl Harness {
    /// `data` = 앱 데이터 폴더, `pick` = 열 보관함
    fn new(git: Git, data: &Path, pick: PathBuf, engine: &Path) -> Self {
        fs::write(
            data.join("settings.json"),
            json!({ "claudePath": engine }).to_string(),
        )
        .unwrap();
        let env: Env = base_env(data).into_iter().collect();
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
        invoke(&self.window, cmd, args)
    }
}

fn invoke(window: &WebviewWindow<MockRuntime>, cmd: &str, args: Value) -> Result<Value, Value> {
    get_ipc_response(
        window,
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

fn run_git(git: &Git, dir: &Path, args: &[&str]) -> String {
    git.run(dir, args).unwrap().trim().to_string()
}

/// 검사 목록 — 이름 · 통과 여부. 차례로 돌며 센다
type Checks = Vec<(&'static str, bool)>;

fn append_metric(path: &Path, line: &Value) {
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap();
    writeln!(f, "{line}").unwrap();
}

/// 한도 읽기 — 환경변수가 있으면 그 값, 없으면 `default_ms`. 정상 시험과 한도 시험이 같이 쓴다
fn time_limit(default_ms: u64) -> Duration {
    Duration::from_millis(
        std::env::var("DOKI_HARNESS_TIME_LIMIT_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default_ms),
    )
}

/// 느린 가짜의 지연 — 픽스처의 `sleep N` 줄에서 읽는다(숫자를 시험에 따로 박지 않는다)
fn slow_delay() -> Duration {
    let script = fs::read_to_string(slow_engine()).unwrap();
    // sh 판은 `sleep N` 줄, Windows 판(.cmd)은 `HARNESS_FAKE_SLEEP_SECS=N` 줄
    let secs = script
        .split(|c: char| c.is_whitespace() || c == '=')
        .skip_while(|w| *w != "sleep" && *w != "HARNESS_FAKE_SLEEP_SECS")
        .nth(1)
        .and_then(|n| n.parse::<u64>().ok())
        .expect("sleep N in slow-claude");
    Duration::from_secs(secs)
}

/// 한도 시험의 한도(ms)
const LIMIT_TEST_MS: u64 = 1500;
/// 취소한 실행이 돌아오기를 기다리는 상한 — 느린 엔진 완주 시간(5초)보다 짧다
const CANCEL_RETURN_MS: u64 = 3000;

/// 한 번 돈 결과 — 한도 시험이 끊김을 직접 단언하는 데 쓴다
struct Run {
    stopped: &'static str,
    duration_ms: u64,
    canceled: Option<Value>,
    clipping_left: bool,
    wiki_written: bool,
    commits_added: i64,
    /// `main` 말고 남은 브랜치 — 취소가 안 먹어 느린 엔진이 끝까지 돌면 위키화 작업 브랜치가 남는다(취소하면 되감겨 없다)
    work_branches: Vec<String>,
}

#[test]
fn s01a_one_clipping_wikify_verify_finalize() {
    let limit = time_limit(600_000);
    let engine = if std::env::var_os("DOKI_HARNESS_SLOW").is_some() {
        slow_engine()
    } else {
        fake_e2e()
    };
    let run = run_s01a(limit, &engine);
    assert_eq!(run.stopped, "none", "time limit {limit:?} exceeded");
}

/// 한도를 넘기면 도는 위키화를 `ingest_cancel` 로 실제 끊는다 — 느린 가짜(5초)에 한도 1.5초
#[test]
fn s01a_time_limit_cancels_the_running_wikify() {
    // 정상 시험과 같은 읽기 함수 — 환경변수를 주면 이 한도도 그 값이 된다(기본 1500ms)
    let run = run_s01a(time_limit(LIMIT_TEST_MS), &slow_engine());
    assert_eq!(run.stopped, "time");
    let delay = slow_delay().as_millis() as u64;
    assert!(
        run.duration_ms < delay - 500,
        "cut at {}ms, engine delay is {delay}ms",
        run.duration_ms
    );
    let outcome = run
        .canceled
        .expect("ingest_start did not return after cancel");
    assert_eq!(outcome["status"], "canceled", "outcome: {outcome}");
    assert!(run.clipping_left, "clipping was consumed");
    assert!(!run.wiki_written, "wiki page exists on main");
    assert_eq!(run.commits_added, 0);
    // 취소와 직접 이어진 단언 — 위 셋은 취소가 안 먹어도 main 만 보아 성립한다. 취소가 안 먹으면 느린 엔진이 끝나
    // 작업 브랜치가 남고(`Succeeded{branch}`), 취소하면 앱이 되감아 `rewound: true` 이고 브랜치가 없다
    assert_eq!(outcome["rewound"], true, "outcome: {outcome}");
    assert!(
        run.work_branches.is_empty(),
        "work branch left after cancel: {:?}",
        run.work_branches
    );
}

fn run_s01a(limit: Duration, engine: &Path) -> Run {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    // `DOKI_HARNESS_KEEP_VAULT` 가 있으면 임시 폴더를 지우지 않는다 — 끝난 뒤 `git -C <root>/vault rev-list --count main` 으로 커밋 수를 직접 셀 수 있다
    let _tmp = if std::env::var_os("DOKI_HARNESS_KEEP_VAULT").is_some() {
        eprintln!("harness: kept {}", root.display());
        let _ = tmp.keep();
        None
    } else {
        Some(tmp)
    };
    let metrics = std::env::var_os("DOKI_HARNESS_RUNS")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("runs.jsonl"));
    let (data, dir) = (root.join("data"), root.join("vault"));
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(&dir).unwrap();

    let git = new_git(&root);
    vault(&git, &dir);
    let clipping =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test/fixtures/harness/clipping-s01.md");
    fs::copy(&clipping, dir.join("Clippings/back-pressure.md")).unwrap();
    let h = Harness::new(new_git(&root), &data, dir.clone(), engine);
    h.call("vault_open", json!({})).unwrap();
    let commits_before = run_git(&git, &dir, &["rev-list", "--count", "main"]);

    let started_at = jiff::Timestamp::now().to_string();
    let t0 = Instant::now();
    let (tx, rx) = mpsc::channel();
    let window = h.window.clone();
    std::thread::spawn(move || tx.send(invoke(&window, "ingest_start", json!({})).unwrap()));
    // 한도를 넘으면 앱의 `ingest_cancel` 을 불러 끊고, 끊긴 실행이 돌려주는 값을 상한 안에 받는다
    let (ingest, canceled, stopped) = match rx.recv_timeout(limit) {
        Ok(outcome) => (Some(outcome), None, "none"),
        Err(_) => {
            h.call("ingest_cancel", json!({})).unwrap();
            let outcome = rx
                .recv_timeout(Duration::from_millis(CANCEL_RETURN_MS))
                .ok();
            (None, outcome, "time")
        }
    };
    // 끊긴 때의 단계 — 마지막 phase 이벤트(없으면 null)
    let stopped_phase = (stopped == "time")
        .then(|| {
            h.events
                .lock()
                .unwrap()
                .iter()
                .rev()
                .find(|(e, p)| e == events::INGEST_EVENT && p["type"] == "phase")
                .map(|(_, p)| p["phase"].clone())
        })
        .flatten()
        .unwrap_or(Value::Null);

    let verify = ingest
        .as_ref()
        .map(|_| verify_vault(&git, &dir, "main", VerifyLane::Ingest));
    let finalize = verify.as_ref().map(|_| {
        h.call("review_finalize", json!({ "rejected": [] }))
            .unwrap()
    });
    let duration_ms = t0.elapsed().as_millis() as u64;
    // 취소가 안 먹었다면 느린 엔진이 끝나 결과물을 낼 때까지 기다린 뒤 본다 — 지연 + 여유 2초
    if stopped == "time" {
        let settle = slow_delay() + Duration::from_secs(2);
        std::thread::sleep(settle.saturating_sub(t0.elapsed()));
    }
    let commits_after = run_git(&git, &dir, &["rev-list", "--count", "main"]);

    let checks: Checks = vec![
        (
            "ingest succeeded",
            ingest.as_ref().is_some_and(|o| o["status"] == "succeeded"),
        ),
        ("verify pass", verify == Some(VerifyOutcome::Pass)),
        (
            "finalize merged",
            finalize.as_ref().is_some_and(|o| o["status"] == "merged"),
        ),
        (
            "clipping archived to raw",
            dir.join("raw/back-pressure.md").is_file(),
        ),
        (
            "clippings queue empty",
            !dir.join("Clippings/back-pressure.md").exists(),
        ),
    ];
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    // tool_calls = ingest:event 의 `tool` 줄 수(가짜 엔진이 흉내낸 도구 호출). context_tokens = 엔진 이벤트에 사용량이 없어 null
    let tool_calls = h
        .events
        .lock()
        .unwrap()
        .iter()
        .filter(|(e, p)| e == events::INGEST_EVENT && p["type"] == "tool")
        .count();
    let metric = json!({
            "scenario": "S01a",
            "engine": "fake",
            "started_at": started_at,
            "duration_ms": duration_ms,
            "tool_calls": tool_calls,
            "context_tokens": null,
            "cost_usd": 0,
            "checks_passed": passed,
            "checks_total": checks.len(),
            "commits_added": commits_after.parse::<i64>().unwrap() - commits_before.parse::<i64>().unwrap(),
            "stopped": stopped,
            "stopped_phase": stopped_phase,
    });
    // 지표 줄 필드 12개 — 하나라도 빠지면 실행 기록을 읽는 쪽이 깨진다. `context_tokens` · `cost_usd` 는 앱이 시험에 사용량을 내주지 않아 null · 0 고정이다(S01b 도 같다)
    assert_eq!(
        metric.as_object().unwrap().len(),
        12,
        "metric fields: {metric}"
    );
    append_metric(&metrics, &metric);

    let commits_added =
        commits_after.parse::<i64>().unwrap() - commits_before.parse::<i64>().unwrap();
    if stopped == "time" {
        return Run {
            stopped,
            duration_ms,
            canceled,
            clipping_left: dir.join("Clippings/back-pressure.md").exists(),
            wiki_written: !run_git(
                &git,
                &dir,
                &["ls-tree", "-r", "--name-only", "main", "wiki/"],
            )
            .lines()
            .all(|f| !f.contains("keep-page")),
            commits_added,
            work_branches: work_branches(&git, &dir),
        };
    }
    // 정상 실행은 git 이 센 `main` 의 커밋이 늘어난다(확정 병합)
    assert!(commits_added >= 1, "commits_added {commits_added}");
    let failed: Vec<&str> = checks
        .iter()
        .filter(|(_, ok)| !*ok)
        .map(|(n, _)| *n)
        .collect();
    assert!(
        failed.is_empty(),
        "failed checks: {failed:?}; verify={verify:?} finalize={finalize:?}"
    );
    Run {
        stopped,
        duration_ms,
        canceled: None,
        clipping_left: false,
        wiki_written: true,
        commits_added,
        work_branches: vec![],
    }
}

/// `main` 이 아닌 로컬 브랜치 이름들
fn work_branches(git: &Git, dir: &Path) -> Vec<String> {
    run_git(
        git,
        dir,
        &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
    )
    .lines()
    .filter(|b| *b != "main")
    .map(str::to_string)
    .collect()
}
