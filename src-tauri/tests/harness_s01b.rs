//! 하네스 S01b — 진짜 `claude` CLI 로 S01a 와 같은 시나리오(클리핑 한 건 → 위키화 → 확정)를 돈다.
//! 켜는 조건: `DOKI_HARNESS_REAL_CLAUDE=1` + `CLAUDE_CONFIG_DIR`(사람이 한 번 로그인해 둔 전용 폴더) + 그 폴더로 `claude auth status` 가 `loggedIn: true`.
//! `DOKI_HARNESS_REAL_CLAUDE` 가 없을 때만 건너뛴다(지표 줄에 `skipped: true` 와 사유). 1 인데 나머지 조건이 안 맞으면 실패한다(사람이 할 일: 전용 폴더에 로그인). 사람의 홈 `.claude` 는 쓰지 않는다.
//! 엔진 환경의 `HOME` 은 사람의 실제 `HOME`(macOS 로그인 정보가 `HOME` 아래 키체인에 있는 것으로 추정 — 확인하지 않음)이고, 볼트 · 앱 데이터 폴더는 임시 폴더다.
//! 로그인 확인(`claude auth status`)도 엔진에 넘기는 것과 같은 환경(`HOME` · `CLAUDE_CONFIG_DIR`)으로 돈다.
//! 지표는 `DOKI_HARNESS_RUNS` 파일에, 없으면 표준 출력에 찍는다.
//! 한도: `DOKI_HARNESS_TIME_LIMIT_MS`(기본 600000) 초과 시 `ingest_cancel`. 모델: `DOKI_HARNESS_MODEL`(기본 haiku) → 앱 설정 `model` → CLI `--model`.
//! `DOKI_HARNESS_KEEP=1` 이면 임시 폴더를 지우지 않고 경로를 찍는다.
//! unix 전용: 사람이 로그인해 둔 macOS · 리눅스 환경(HOME · 키체인)을 전제로 하는 수동 시험이고 CI 는 `DOKI_HARNESS_REAL_CLAUDE` 가 없어 어차피 건너뛴다. ui-hangul-ignore: 테스트 주석
#![cfg(unix)]

use std::collections::{BTreeMap, BTreeSet};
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
    std::os::unix::fs::symlink(bin, root.join("bin/git")).unwrap();
    std::os::unix::fs::symlink(which, root.join("libexec/git-core")).unwrap();
    GitRuntime::from_root(root).expect("system git")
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

/// 엔진에 넘기는 환경 — 사람의 실제 `HOME` + 전용 로그인 폴더. 로그인 확인도 같은 것으로 돈다
fn engine_env(config_dir: &Path) -> Env {
    [
        (
            "HOME".to_string(),
            std::env::var("HOME").unwrap_or_default(),
        ),
        (
            "PATH".to_string(),
            std::env::var("PATH").unwrap_or_default(),
        ),
        (
            "CLAUDE_CONFIG_DIR".to_string(),
            config_dir.to_string_lossy().into_owned(),
        ),
    ]
    .into_iter()
    .chain(
        ["USER", "LOGNAME"]
            .into_iter()
            .filter_map(|k| Some((k.to_string(), std::env::var(k).ok()?))),
    )
    .collect()
}

/// 실제 HOME 바로 아래 항목 이름 — 실행 전후 추가 · 삭제 비교용(재귀 안 함, 수정 시각은 다른 프로그램 활동이 섞여 보지 않는다)
fn home_top(home: &str) -> BTreeSet<String> {
    fs::read_dir(home)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect()
}

/// PATH 에서 `claude` 찾기 — 앱 설정의 `claudePath` 에 절대 경로가 필요하다
fn find_claude() -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join("claude"))
        .find(|p| p.is_file())
}

/// 엔진에 넘길 환경으로 `claude auth status` — `loggedIn: true` 인지. 로그인 파일은 열지 않는다(CLI 가 읽는다)
fn logged_in(claude: &Path, config_dir: &Path) -> bool {
    std::process::Command::new(claude)
        .args(["auth", "status"])
        .env_clear()
        .envs(engine_env(config_dir))
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok())
        .is_some_and(|v| v["loggedIn"] == Value::Bool(true))
}

/// 켠 뒤 조건 미충족 사유 — 없으면 진짜로 돈다. 로그인 폴더 · claude · 로그인 상태를 차례로 본다
fn not_ready_reason() -> Option<String> {
    let Some(dir) = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from) else {
        return Some("CLAUDE_CONFIG_DIR 없음".into());
    };
    let Some(claude) = find_claude() else {
        return Some("PATH 에 claude 없음".into());
    };
    (!logged_in(&claude, &dir)).then(|| "claude auth status 가 loggedIn:true 가 아님".into())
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
    // 켰는데 준비가 안 됐으면 건너뛰지 않고 실패 — 건너뜀이 통과로 보이면 안 된다
    if let Some(reason) = not_ready_reason() {
        append_metric(
            &json!({ "scenario": "S01b", "engine": "real", "skipped": false, "failed": true, "reason": reason }),
        );
        panic!("진짜 실행을 켰는데 준비 안 됨: {reason}. 사람이 할 일: 전용 폴더에 로그인");
    }
    let config_dir = PathBuf::from(std::env::var_os("CLAUDE_CONFIG_DIR").unwrap());
    let claude = find_claude().unwrap();
    let limit = Duration::from_millis(
        std::env::var("DOKI_HARNESS_TIME_LIMIT_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(600_000),
    );
    let model = std::env::var("DOKI_HARNESS_MODEL").unwrap_or_else(|_| "haiku".into());

    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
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
    let real_home = std::env::var("HOME").unwrap();
    // 안전 확인 — 이 실행이 쓰는 임시 볼트와 실제 HOME(토큰 · 이메일 없음)
    eprintln!("안전: 임시 볼트={} 실제 HOME={real_home}", dir.display());
    let home_before = home_top(&real_home);
    let h = Harness::new(
        new_git(&root),
        &data,
        dir.clone(),
        &claude,
        &model,
        engine_env(&config_dir),
    );
    h.call("vault_open", json!({})).unwrap();
    // 앱이 엔진에 넘기는 환경(`AppState::cli_env`)의 로그인 폴더가 전용 폴더이고, 사람의 홈 `.claude` 가 아니다
    let app_env = h.app.state::<AppState>().cli_env();
    let config_passed = app_env
        .get("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .as_deref()
        == Some(config_dir.as_path())
        && config_dir != Path::new(&real_home).join(".claude");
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
        let after = home_top(&real_home);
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
        "auth": "subscription-login",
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
    assert!(
        failed.is_empty(),
        "failed checks: {failed:?}; ingest={ingest:?} verify={verify:?} finalize={finalize:?}"
    );
}
