//! 하네스 S01b — 진짜 `claude` CLI 로 S01a 와 같은 시나리오(클리핑 한 건 → 위키화 → 확정)를 돈다.
//! 켜는 조건: `DOKI_HARNESS_REAL_CLAUDE=1` + 인증 둘 중 하나.
//! (가) `CLAUDE_CONFIG_DIR`(사람이 한 번 로그인해 둔 전용 폴더) + 그 폴더로 `claude auth status` 가 `loggedIn: true`.
//! (나) 환경변수 `CLAUDE_CODE_OAUTH_TOKEN`(비어 있지 않음) — CI 용. 설정 폴더는 시험이 만든 임시 폴더이고, 토큰은 엔진 환경에만 넘긴다.
//!     `auth status` 결과는 찍기만 한다. 토큰 값은 출력 · 지표 · 파일에 넣지 않고, 끝에 임시 폴더 아래 어떤 파일에도 없는지 확인한다.
//! `DOKI_HARNESS_REAL_CLAUDE` 가 없을 때만 건너뛴다(지표 줄에 `skipped: true` 와 사유). 1 인데 (가)도 (나)도 아니면 실패한다. 사람의 홈 `.claude` 는 쓰지 않는다.
//! 엔진 환경은 `PASS_KEYS`(unix: `HOME` · `PATH` …, Windows: `USERPROFILE` · `SystemRoot` · `PATHEXT` …) + 로그인 폴더이고, 볼트 · 앱 데이터 폴더는 임시 폴더다.
//! `DOKI_HARNESS_SKIP_HOME_CHECK=1` 이면 홈 바로 아래 항목 비교를 건너뛴다(CI 실행기의 홈은 다른 프로세스가 바꾼다. 지표 `home_check: "skipped"`).
//! 지표는 `DOKI_HARNESS_RUNS` 파일에, 없으면 표준 출력에 찍는다.
//! 한도: `DOKI_HARNESS_TIME_LIMIT_MS`(기본 600000) 초과 시 `ingest_cancel`. 모델: `DOKI_HARNESS_MODEL`(기본 haiku) → 앱 설정 `model` → CLI `--model`.
//! `DOKI_HARNESS_KEEP=1` 이면 임시 폴더를 지우지 않고 경로를 찍는다.
//! Windows 경로는 미검증(CI 로 확인). ui-hangul-ignore: 테스트 주석

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use doki_cli::resolve::{Env, cli_candidates};
use doki_git::{Git, GitRuntime, host_target};
use doki_lib::{AppInfo, AppState, events, specta_builder};
use doki_settings::SettingsStore;
use doki_verify::{VerifyLane, VerifyOutcome, verify_vault};
use serde_json::{Value, json};
use tauri::Manager;
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, WebviewWindow, WebviewWindowBuilder};

type Seen = Arc<Mutex<Vec<(String, Value)>>>;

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
    let empty = plain(&empty);
    for key in ["GIT_CONFIG_GLOBAL", "GIT_CONFIG_SYSTEM"] {
        base.insert(key.into(), empty.clone());
    }
    Git::new(git_runtime(scratch), base.into_iter().collect()).unwrap()
}

/// 앱이 만드는 뼈대 보관함(vault-skeleton) — `ipc_review.rs` 와 같다
fn vault(git: &Git, d: &Path) {
    let skeleton = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../resources/vault-kit/projects/doki-app/vault-skeleton");
    doki_vault::create_vault(git, d, &skeleton, None).expect("create vault");
}

struct Harness {
    app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    events: Seen,
}

impl Harness {
    /// 진짜 엔진용 — `env` 는 `engine_env`(실제 HOME + 전용 로그인 폴더). 앱 데이터 · 볼트는 임시 폴더
    fn new(git: Git, data: &Path, pick: PathBuf, engine: &Path, model: &str, env: Env) -> Self {
        fs::write(
            data.join("settings.json"),
            json!({ "claudePath": engine, "model": model }).to_string(),
        )
        .unwrap();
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
            app,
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

/// 지표 줄 — `DOKI_HARNESS_RUNS` 가 있으면 그 파일에 덧붙이고, 없으면 표준 출력에만 찍는다(임시 폴더에 쓰지 않는다)
fn append_metric(line: &Value) {
    if let Some(t) = oauth_token() {
        assert!(!line.to_string().contains(&t), "token found in metric line");
    }
    if let Some(path) = std::env::var_os("DOKI_HARNESS_RUNS") {
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        writeln!(f, "{line}").unwrap();
    }
    println!("지표 {line}");
}

/// 엔진 환경에 그대로 넘기는 이 프로세스 환경 — CLI 와 node 가 도는 데 필요한 것만(Windows 는 SystemRoot · PATHEXT · ComSpec 이 있어야 `.cmd` 가 돈다. Windows 미검증)
const PASS_KEYS: &[&str] = if cfg!(windows) {
    &[
        "USERPROFILE",
        "SystemRoot",
        "SystemDrive",
        "windir",
        "APPDATA",
        "LOCALAPPDATA",
        "TEMP",
        "TMP",
        "PATH",
        "PATHEXT",
        "USERNAME",
        "ComSpec",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
        "HOMEDRIVE",
        "HOMEPATH",
        "CLAUDE_CODE_GIT_BASH_PATH",
    ]
} else {
    &["HOME", "PATH", "USER", "LOGNAME"]
};

/// `\\?\` 접두를 뗀 경로 문자열 — canonicalize 결과를 환경 · git 설정에 넘길 때 쓴다
fn plain(p: &Path) -> String {
    let s = p.to_string_lossy();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
}

/// 사람의 실제 홈 — 홈 변경 확인용
fn real_home() -> String {
    std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default()
}

/// 토큰 방식 — 환경변수 `CLAUDE_CODE_OAUTH_TOKEN`(비어 있지 않음). 값은 어디에도 찍지 않는다
fn oauth_token() -> Option<String> {
    std::env::var("CLAUDE_CODE_OAUTH_TOKEN")
        .ok()
        .filter(|v| !v.is_empty())
}

/// 글에서 토큰 값을 가린다 — 패닉 메시지에 쓴다
fn redact(s: String) -> String {
    oauth_token().map_or(s.clone(), |t| s.replace(&t, "***"))
}

/// 시작 실패 · 인증 실패를 단언 목록보다 먼저 알아본다 — `("spawn" | "auth", 앞세울 사유)`. 토큰 값은 찍지 않는다
fn engine_stop(events: &[Value]) -> Option<(&'static str, String)> {
    let spawn = events
        .iter()
        .find(|e| e["type"] == "engine-fail" && e["reason"] == "session-start-failed");
    if let Some(e) = spawn {
        return Some((
            "spawn",
            e["detail"].as_str().unwrap_or_default().to_string(),
        ));
    }
    let text = Value::Array(events.to_vec()).to_string();
    let auth = text.contains("OAuth access token is invalid")
        || text.contains("401") && text.contains("authenticate")
        || text.contains("login-needed");
    auth.then(|| ("auth", "등록된 토큰이 유효하지 않다(401)".to_string()))
}

/// 임시 폴더 아래 어떤 파일에도 토큰 문자열이 없다 — 못 읽는 파일은 건너뛴다. 걸린 경로 목록(값은 아님)
fn token_files(dir: &Path, token: &str) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .flat_map(|e| {
            let p = e.path();
            if p.is_dir() {
                token_files(&p, token)
            } else {
                fs::read(&p)
                    .ok()
                    .filter(|b| b.windows(token.len()).any(|w| w == token.as_bytes()))
                    .map(|_| vec![p])
                    .unwrap_or_default()
            }
        })
        .collect()
}

/// 같은 폴더인가 — canonicalize 결과끼리(접두사 차이 무시). 못 하면 글자 그대로
fn same_path(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => plain(&x) == plain(&y),
        _ => a == b,
    }
}

/// 이 프로세스 환경에서 `PASS_KEYS` 만 — 탐지 · 엔진 환경의 바탕
fn base_env() -> Env {
    PASS_KEYS
        .iter()
        .filter_map(|k| Some((k.to_string(), std::env::var(k).ok()?)))
        .collect()
}

/// 엔진에 넘기는 환경 — 바탕 + 로그인 폴더(+ 토큰 방식이면 토큰). 로그인 확인도 같은 것으로 돈다
fn engine_env(config_dir: &Path, token: Option<&str>) -> Env {
    base_env()
        .into_iter()
        .chain([("CLAUDE_CONFIG_DIR".to_string(), plain(config_dir))])
        .chain(token.map(|t| ("CLAUDE_CODE_OAUTH_TOKEN".to_string(), t.to_string())))
        .collect()
}

/// 실제 홈 바로 아래 항목 이름 — 실행 전후 추가 · 삭제 비교용(재귀 안 함, 수정 시각은 다른 프로그램 활동이 섞여 보지 않는다)
fn home_top(home: &str) -> BTreeSet<String> {
    fs::read_dir(home)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect()
}

/// `claude` 찾기 — 앱의 후보 탐지(Windows 는 PATHEXT · npm `.cmd`)를 그대로 쓴다. 앱 설정의 `claudePath` 에 절대 경로가 필요하다
fn find_claude() -> Option<PathBuf> {
    let found: Vec<PathBuf> = cli_candidates("claude", None, &base_env(), cfg!(windows))
        .into_iter()
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .collect();
    // Windows 에서는 `.exe`(네이티브)를 `.cmd`(npm 묶음)보다 먼저 — `.cmd` 는 줄바꿈 든 인자를 못 받는다
    let pick = found
        .iter()
        .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")))
        .or(found.first())
        .cloned();
    eprintln!(
        "claude 실행 파일: {}",
        pick.as_ref()
            .and_then(|p| p.file_name())
            .map_or("없음".into(), |n| n.to_string_lossy().into_owned())
    );
    pick
}

/// 엔진에 넘길 환경으로 `claude auth status` — `loggedIn: true` 인지. 로그인 파일은 열지 않는다(CLI 가 읽는다)
fn logged_in(claude: &Path, config_dir: &Path, token: Option<&str>) -> bool {
    std::process::Command::new(claude)
        .args(["auth", "status"])
        .env_clear()
        .envs(engine_env(config_dir, token))
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok())
        .is_some_and(|v| v["loggedIn"] == Value::Bool(true))
}

/// 진짜 실행에 쓸 것 — claude 실행 파일, 로그인 폴더, 토큰(토큰 방식일 때). 못 맞추면 사유.
/// (가) `CLAUDE_CONFIG_DIR` + `claude auth status` loggedIn / (나) `CLAUDE_CODE_OAUTH_TOKEN`: 폴더는 `root` 아래 새 폴더,
/// `auth status` 결과는 찍기만 하고(토큰 방식에서는 true 가 안 나올 수 있다) 진행한다 — 안 되면 앱이 `login-needed` 를 낸다
fn ready(root: &Path) -> Result<(PathBuf, PathBuf, Option<String>), String> {
    let token = oauth_token();
    let claude = find_claude().ok_or("PATH 에 claude 없음")?;
    let config_dir = match (&token, std::env::var_os("CLAUDE_CONFIG_DIR")) {
        (Some(_), _) => {
            let d = root.join("claude-config");
            fs::create_dir_all(&d).unwrap();
            d
        }
        (None, Some(d)) => PathBuf::from(d),
        (None, None) => return Err("CLAUDE_CONFIG_DIR 도 CLAUDE_CODE_OAUTH_TOKEN 도 없음".into()),
    };
    let ok = logged_in(&claude, &config_dir, token.as_deref());
    eprintln!("claude auth status loggedIn={ok}");
    if token.is_none() && !ok {
        return Err("claude auth status 가 loggedIn:true 가 아님".into());
    }
    Ok((claude, config_dir, token))
}

#[test]
fn s01b_real_claude() {
    if std::env::var("DOKI_HARNESS_REAL_CLAUDE").as_deref() != Ok("1") {
        let reason = "DOKI_HARNESS_REAL_CLAUDE=1 이 아님";
        eprintln!("건너뜀: {reason} (진짜 Claude 를 부르지 않았다)");
        append_metric(
            &json!({ "scenario": "S01b", "engine": "real", "skipped": true, "skip_reason": reason }),
        );
        return;
    }
    let limit = Duration::from_millis(
        std::env::var("DOKI_HARNESS_TIME_LIMIT_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(600_000),
    );
    let model = std::env::var("DOKI_HARNESS_MODEL").unwrap_or_else(|_| "haiku".into());

    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    // 켰는데 준비가 안 됐으면 건너뛰지 않고 실패 — 건너뜀이 통과로 보이면 안 된다
    let (claude, config_dir, token) = ready(&root).unwrap_or_else(|reason| {
        append_metric(
            &json!({ "scenario": "S01b", "engine": "real", "skipped": false, "failed": true, "reason": reason }),
        );
        panic!(
            "진짜 실행을 켰는데 준비 안 됨: {reason}. 사람이 할 일: 전용 폴더에 로그인하거나 CLAUDE_CODE_OAUTH_TOKEN 을 준다"
        )
    });
    let skip_home = std::env::var("DOKI_HARNESS_SKIP_HOME_CHECK").as_deref() == Ok("1");
    if std::env::var("DOKI_HARNESS_KEEP").as_deref() == Ok("1") {
        eprintln!("임시 폴더 유지: {}", root.display());
        std::mem::forget(tmp); // ponytail: 지우지 않고 남긴다 — 조사 뒤 사람이 지운다
    }
    let (data, dir) = (root.join("data"), root.join("vault"));
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(&dir).unwrap();

    let git = new_git(&root);
    vault(&git, &dir);
    let clipping =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test/fixtures/harness/clipping-s01.md");
    fs::copy(&clipping, dir.join("Clippings/back-pressure.md")).unwrap();
    let real_home = real_home();
    // 안전 확인 — 이 실행이 쓰는 임시 볼트와 실제 HOME(토큰 · 이메일 없음)
    eprintln!("안전: 임시 볼트={} 실제 HOME={real_home}", dir.display());
    let home_before = if skip_home {
        BTreeSet::new()
    } else {
        home_top(&real_home)
    };
    let h = Harness::new(
        new_git(&root),
        &data,
        dir.clone(),
        &claude,
        &model,
        engine_env(&config_dir, token.as_deref()),
    );
    h.call("vault_open", json!({})).unwrap();
    // 앱이 엔진에 넘기는 환경(`AppState::cli_env`)의 로그인 폴더가 전용 폴더이고, 사람의 홈 `.claude` 가 아니다
    let app_env = h.app.state::<AppState>().cli_env();
    let config_passed = app_env
        .get("CLAUDE_CONFIG_DIR")
        .is_some_and(|d| same_path(Path::new(d), &config_dir))
        && !same_path(&config_dir, &Path::new(&real_home).join(".claude"));
    assert!(
        config_passed,
        "engine CLAUDE_CONFIG_DIR is not the dedicated dir: {:?}",
        app_env.get("CLAUDE_CONFIG_DIR")
    );
    let wiki_before = run_git(
        &git,
        &dir,
        &["ls-tree", "-r", "--name-only", "main", "wiki/"],
    );
    let head_before = run_git(&git, &dir, &["rev-parse", "main"]);
    let commits_before: i64 = run_git(&git, &dir, &["rev-list", "--count", "main"])
        .parse()
        .unwrap();

    let started_at = jiff::Timestamp::now().to_string();
    let t0 = Instant::now();
    let (tx, rx) = mpsc::channel();
    let window = h.window.clone();
    std::thread::spawn(move || tx.send(invoke(&window, "ingest_start", json!({})).unwrap()));
    let (ingest, stopped) = match rx.recv_timeout(limit) {
        Ok(outcome) => (Some(outcome), "none"),
        Err(mpsc::RecvTimeoutError::Timeout) => {
            h.call("ingest_cancel", json!({})).unwrap();
            let _ = rx.recv_timeout(Duration::from_secs(30));
            (None, "time")
        }
        // 스레드 안 invoke 가 패닉해 채널이 끊김 — 시간 초과와 구분한다
        Err(mpsc::RecvTimeoutError::Disconnected) => (None, "panic"),
    };
    let verify = ingest
        .as_ref()
        .map(|_| verify_vault(&git, &dir, "main", VerifyLane::Ingest));
    let verify_pass = verify == Some(VerifyOutcome::Pass);
    let finalize = ingest
        .as_ref()
        .filter(|o| o["status"] == "succeeded")
        .map(|_| {
            h.call("review_finalize", json!({ "rejected": [] }))
                .unwrap()
        });
    let duration_ms = t0.elapsed().as_millis() as u64;

    let wiki_after = run_git(
        &git,
        &dir,
        &["ls-tree", "-r", "--name-only", "main", "wiki/"],
    );
    let new_notes: Vec<&str> = wiki_after
        .lines()
        .filter(|f| {
            f.ends_with(".md") && !f.ends_with("INDEX.md") && !wiki_before.lines().any(|b| b == *f)
        })
        .collect();
    let commits_added = run_git(&git, &dir, &["rev-list", "--count", "main"])
        .parse::<i64>()
        .unwrap()
        - commits_before;
    // 새 커밋이 `wiki/` 아래 파일을 바꿨는가 — 실행 전 HEAD 와 달라야 한다
    let head_after = run_git(&git, &dir, &["rev-parse", "main"]);
    let wiki_commit = head_after != head_before
        && !run_git(
            &git,
            &dir,
            &[
                "diff",
                "--name-only",
                &head_before,
                &head_after,
                "--",
                "wiki/",
            ],
        )
        .is_empty();
    // 주제 일치는 프로그램이 판정하지 않는다(판정 에이전트의 몫)
    let body_of = |f: &str| {
        git.run(&dir, &["show", &format!("main:{f}")])
            .unwrap_or_default()
    };
    // (가) 새 노트는 모두 frontmatter(`---`)로 시작
    let front_ok = !new_notes.is_empty() && new_notes.iter().all(|f| body_of(f).starts_with("---"));
    // (나) `wiki/topics/` 밖 본문 노트가 1개 이상이고, 각각 200바이트 이상 + frontmatter 의 `sources` 에 `raw/` 경로(문자열 검사)
    let main_notes: Vec<&&str> = new_notes
        .iter()
        .filter(|f| !f.starts_with("wiki/topics/"))
        .collect();
    let main_ok = !main_notes.is_empty()
        && main_notes.iter().all(|f| {
            let body = body_of(f);
            let front = body.split("---").nth(1).unwrap_or_default();
            body.len() >= 200 && front.contains("sources") && front.contains("raw/")
        });
    // 원본 이동 — `Clippings/` 에서 사라지고 `raw/` 에 같은 이름
    let moved_ok = !dir.join("Clippings/back-pressure.md").exists()
        && dir.join("raw/back-pressure.md").is_file();
    let (home_added, home_removed) = {
        let after = if skip_home {
            BTreeSet::new()
        } else {
            home_top(&real_home)
        };
        (
            after.difference(&home_before).cloned().collect::<Vec<_>>(),
            home_before.difference(&after).cloned().collect::<Vec<_>>(),
        )
    };
    let home_changed: Vec<String> = home_added
        .iter()
        .map(|k| format!("+{k}"))
        .chain(home_removed.iter().map(|k| format!("-{k}")))
        .collect();
    let status = ingest
        .as_ref()
        .map(|o| o["status"].clone())
        .unwrap_or(Value::Null);
    let ingest_events: Vec<Value> = h
        .events
        .lock()
        .unwrap()
        .iter()
        .filter(|(e, _)| e == events::INGEST_EVENT)
        .map(|(_, p)| p.clone())
        .collect();
    if let Some((kind, why)) = engine_stop(&ingest_events) {
        append_metric(
            &json!({ "scenario": "S01b", "engine": "real", "failed": true, "stopped": kind, "reason": why }),
        );
        panic!(
            "{}",
            if kind == "auth" {
                "인증 실패: 등록된 토큰이 유효하지 않다. 사람이 할 일: 토큰을 다시 등록한다"
                    .to_string()
            } else {
                format!("엔진 시작 실패: {why}")
            }
        );
    }
    // 사람 입력 0회 = 시험이 ingest_start · (한도 시) ingest_cancel · review_finalize 외 응답을 보내지 않았다(코드 구조)
    let checks: Vec<(&str, bool)> = vec![
        ("engine env has config dir", config_passed),
        ("finished within limit", stopped == "none"),
        ("ingest status succeeded", status == "succeeded"),
        ("verify pass", verify_pass),
        ("new wiki note >= 1", !new_notes.is_empty()),
        ("all new wiki notes have frontmatter", front_ok),
        (
            "non-topic note >= 1, each >= 200 bytes with raw/ sources",
            main_ok,
        ),
        ("clipping moved Clippings/ -> raw/", moved_ok),
        ("home top-level unchanged", home_changed.is_empty()),
        ("new commit changed wiki/", wiki_commit),
    ];
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    let evs = h.events.lock().unwrap();
    let tool_calls = evs
        .iter()
        .filter(|(e, p)| e == events::INGEST_EVENT && p["type"] == "tool")
        .count();
    // 앱이 내주는 사용량은 모델 이름과 컨텍스트 비율뿐이다(토큰 수 · 비용은 시험에 오지 않는다)
    let usage = evs
        .iter()
        .rev()
        .find(|(e, p)| e == events::INGEST_EVENT && p["type"] == "usage")
        .map(|(_, p)| p["usage"].clone());
    append_metric(&json!({
        "scenario": "S01b",
        "engine": "real",
        "auth": if token.is_some() { "oauth-token" } else { "subscription-login" },
        "home_check": if skip_home { "skipped" } else { "checked" },
        "model": usage.as_ref().map(|u| u["model"].clone()).filter(|m| !m.is_null()).unwrap_or(json!(model)),
        "started_at": started_at,
        "duration_ms": duration_ms,
        "tool_calls": tool_calls,
        "context_tokens": null,
        "context_percent": usage.as_ref().map(|u| u["contextPercent"].clone()),
        "cost_usd": null,
        "checks_passed": passed,
        "checks_total": checks.len(),
        "commits_added": commits_added,
        "new_wiki_notes": new_notes.len(),
        "stopped": stopped,
        "verify_pass": verify_pass,
        "home_top_changed": home_changed,
    }));
    let failed: Vec<&str> = checks
        .iter()
        .filter(|(_, ok)| !*ok)
        .map(|(n, _)| *n)
        .collect();
    // 토큰 방식: 임시 폴더(볼트 · 앱 데이터 · 설정 폴더) 아래 어떤 파일에도 토큰이 없다
    if let Some(t) = &token {
        let found = token_files(&root, t);
        assert!(found.is_empty(), "token string found in files: {found:?}");
    }
    assert!(
        failed.is_empty(),
        "{}",
        redact(format!(
            "failed checks: {failed:?}; ingest={ingest:?} verify={verify:?} finalize={finalize:?}"
        ))
    );
}
