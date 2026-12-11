//! 하네스 S04b — 진짜 `claude` CLI 로 채팅 답변을 받고, 답이 나오기까지 쓴 도구 호출 수 · 종류를 잰다(위키화는 초안 방식이라 도구가 0회 — 2026-12-10 오너 결정).
//! 켜는 조건 · 인증 둘((가) 로그인 폴더 (나) `CLAUDE_CODE_OAUTH_TOKEN`) · 토큰을 흘리지 않는 장치 · `DOKI_HARNESS_SKIP_HOME_CHECK` 는 `harness_s01b.rs` 와 같다:
//! `DOKI_HARNESS_REAL_CLAUDE` 가 없으면 건너뛰고(지표에 `skipped: true`), `=1` 인데 (가)도 (나)도 아니면 실패한다.
//! 권한: 입력칸 방식은 `ask`(기본, 가장 좁다 — `claude --permission-mode default`). 권한 요청이 오면 시험이 앱의 `chat_answer_permission` 으로
//! 읽기 도구(Read · Glob · Grep)는 허용하고 그 밖은 거부한다. 사람 입력은 0회, 시험이 대신 답한 횟수는 `permission_prompts`.
//! 한도: `DOKI_HARNESS_TIME_LIMIT_MS`(기본 300000) 초과 시 `chat_stop` 후 실패. 모델: `DOKI_HARNESS_MODEL`(기본 haiku) → 앱 설정 `model`.
//! 지표는 `DOKI_HARNESS_RUNS` 파일에, 없으면 표준 출력에. `DOKI_HARNESS_KEEP=1` 이면 임시 볼트를 남기고 경로를 찍는다.
//! Windows 경로는 미검증(CI 로 확인). 가짜 세션 집계 시험은 셸 + perl 이라 unix 전용. ui-hangul-ignore: 테스트 주석

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use doki_cli::resolve::{Env, cli_candidates};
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
    // 강제 경로 — 있으면 그대로(npm `.cmd` 같은 특정 설치본 시험용)
    if let Some(p) = std::env::var_os("DOKI_HARNESS_CLAUDE_BIN").filter(|v| !v.is_empty()) {
        let p = PathBuf::from(p);
        return p.is_file().then_some(p);
    }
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

/// 지표용 — 실행 파일 이름(확장자 포함, 경로 제외)과 `--version` 첫 줄
fn claude_info(claude: &Path) -> Value {
    let version = std::process::Command::new(claude)
        .arg("--version")
        .output()
        .ok()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .to_string()
        });
    json!({
        "claude_exe": claude.file_name().map(|n| n.to_string_lossy().into_owned()),
        "claude_version": version,
    })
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

struct Harness {
    _app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    events: Seen,
}

impl Harness {
    /// `engine` = claude 실행 파일, `model` = 앱 설정 `model`(없으면 설정에 쓰지 않는다), `env` = 엔진에 넘길 환경
    fn new(
        git: Git,
        data: &Path,
        pick: PathBuf,
        engine: &Path,
        model: Option<&str>,
        env: Env,
    ) -> Self {
        let settings = match model {
            Some(m) => json!({ "claudePath": engine, "model": m }),
            None => json!({ "claudePath": engine }),
        };
        fs::write(data.join("settings.json"), settings.to_string()).unwrap();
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
}

/// 화면이 하는 권한 답 — 읽기 도구(Read · Glob · Grep)만 허용하고 그 밖은 거부한다
const fn permission_answer(tool: &str) -> &'static str {
    match tool.as_bytes() {
        b"Read" | b"Glob" | b"Grep" => "allow",
        _ => "deny",
    }
}

/// 쓰기 계열 도구 이름 — 이 도구 이벤트가 하나라도 오면 시험이 실패한다. 셸(Bash)은 실패 조건이 아니다(명령은 `shell_commands` 에 남긴다)
const WRITE_TOOLS: [&str; 4] = ["Write", "Edit", "MultiEdit", "NotebookEdit"];

/// 읽기 도구 · 셸 — 이 밖의 도구(Task · WebFetch · MCP 등)는 지표 `other_tools` 에 이름별로 남긴다
const KNOWN_TOOLS: [&str; 4] = ["Read", "Glob", "Grep", "Bash"];

/// 한 턴의 결과 — 모든 수치는 앱이 낸 `chat:event` 에서 센다
struct Turn {
    events: Vec<Value>,
    answer: String,
    /// 도구 이벤트 수 · 이름별
    tools: BTreeMap<String, u64>,
    /// 도구 이름 · 실행 순서
    sequence: Vec<String>,
    /// 셸(Bash) 호출의 명령 내용 — 각 200자까지
    shell: Vec<String>,
    /// 권한 요청 이벤트 수 · 도구 이름별
    prompted: BTreeMap<String, u64>,
    prompts: u64,
    denied: Vec<String>,
    first_text_ms: Option<u64>,
    duration_ms: u64,
    timed_out: bool,
}

impl Turn {
    fn tool_calls(&self) -> u64 {
        self.tools.values().sum()
    }
    fn write_calls(&self) -> u64 {
        WRITE_TOOLS.iter().filter_map(|t| self.tools.get(*t)).sum()
    }
    /// 권한 요청 없이 실행된 도구 · 이름별 — 근사치다: 도구 이벤트 수에서 같은 이름의 권한 요청 수를 뺀다
    /// (권한 요청 하나가 도구 이벤트 하나에 대응한다고 본다. 한 요청에 여러 번 쓰이거나 이벤트 순서가 어긋나면 어긋난다)
    fn unprompted(&self) -> BTreeMap<String, u64> {
        self.tools
            .iter()
            .map(|(n, c)| {
                (
                    n.clone(),
                    c.saturating_sub(self.prompted.get(n).copied().unwrap_or(0)),
                )
            })
            .filter(|(_, c)| *c > 0)
            .collect()
    }
    /// 읽기 도구 · 셸이 아닌 도구 · 이름별
    fn other_tools(&self) -> BTreeMap<&String, &u64> {
        self.tools
            .iter()
            .filter(|(n, _)| !KNOWN_TOOLS.contains(&n.as_str()))
            .collect()
    }
    /// 오류 · 취소 없이 끝났다
    fn done_ok(&self) -> bool {
        !self.timed_out
            && self.events.last() == Some(&json!({"type": "done", "ok": true, "canceled": false}))
    }
}

/// 질문 한 건을 `chat_ask`(입력칸 방식 `ask`)로 보내고, 권한 요청에 답하며 done 까지 기다린다. 한도를 넘으면 `chat_stop`
fn drive(h: &Harness, question: &str, limit: Duration) -> Turn {
    let t0 = Instant::now();
    let outcome = h
        .call(
            "chat_ask",
            json!({
                "question": question,
                "conversationId": null,
                "context": { "permissionMode": "ask" },
            }),
        )
        .unwrap();
    assert_eq!(outcome["status"], "started", "{outcome}");
    let id = outcome["conversationId"].as_str().unwrap().to_string();
    let mut answered: BTreeSet<String> = BTreeSet::new();
    let mut prompted: BTreeMap<String, u64> = BTreeMap::new();
    let (mut prompts, mut denied, mut first_text_ms) = (0u64, Vec::new(), None);
    let (mut timed_out, mut stopped_at) = (false, None::<Instant>);
    let events = loop {
        let seen = h.chat(&id);
        for e in seen.iter().filter(|e| e["type"] == "permission") {
            let (req, tool) = (e["id"].as_str().unwrap(), e["tool"].as_str().unwrap());
            if !answered.insert(req.to_string()) {
                continue;
            }
            let answer = permission_answer(tool);
            h.call(
                "chat_answer_permission",
                json!({ "conversationId": id, "requestId": req, "answer": answer }),
            )
            .unwrap();
            prompts += 1;
            *prompted.entry(tool.to_string()).or_default() += 1;
            if answer == "deny" {
                denied.push(tool.to_string());
            }
        }
        if first_text_ms.is_none() && seen.iter().any(|e| e["type"] == "text") {
            first_text_ms = Some(t0.elapsed().as_millis() as u64);
        }
        if seen.iter().any(|e| e["type"] == "done") {
            break seen;
        }
        if !timed_out && t0.elapsed() > limit {
            timed_out = true;
            stopped_at = Some(Instant::now());
            h.call("chat_stop", json!({ "conversationId": id }))
                .unwrap();
        }
        // 멈춘 뒤에도 done 이 안 오면 무한 대기하지 않고 끝낸다
        assert!(
            stopped_at.is_none_or(|s| s.elapsed() < Duration::from_secs(30)),
            "no done after chat_stop: {seen:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    let mut tools: BTreeMap<String, u64> = BTreeMap::new();
    for e in events.iter().filter(|e| e["type"] == "tool") {
        *tools
            .entry(e["name"].as_str().unwrap().to_string())
            .or_default() += 1;
    }
    let sequence: Vec<String> = events
        .iter()
        .filter(|e| e["type"] == "tool")
        .map(|e| e["name"].as_str().unwrap().to_string())
        .collect();
    let shell: Vec<String> = events
        .iter()
        .filter(|e| e["type"] == "tool" && e["name"] == "Bash")
        .map(|e| {
            e["target"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .take(200)
                .collect()
        })
        .collect();
    let answer = events
        .iter()
        .filter(|e| e["type"] == "text")
        .filter_map(|e| e["text"].as_str())
        .collect();
    Turn {
        events,
        answer,
        tools,
        sequence,
        shell,
        prompted,
        prompts,
        denied,
        first_text_ms,
        duration_ms: t0.elapsed().as_millis() as u64,
        timed_out,
    }
}

/// 볼트의 git 상태 한 덩어리 — 채팅이 파일을 바꿨는지 전후 비교용
fn vault_status(git: &Git, dir: &Path) -> String {
    run_git(git, dir, &["status", "--porcelain"])
}

/// 답에 `<num><공백?><단위>` 가 있다 — 앞이 숫자면(`147초`) 세지 않는다. regex 는 의존성에 없어 문자열로 찾는다
fn has_count(answer: &str, num: &str, units: &[&str]) -> bool {
    answer.match_indices(num).any(|(i, _)| {
        let before_digit = answer[..i]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_ascii_digit());
        let rest = answer[i + num.len()..].trim_start();
        !before_digit && units.iter().any(|u| rest.starts_with(u))
    })
}

const ZORVEX_Q: &str =
    "Zorvex 프로토콜의 기본 재시도 간격과 상한을 볼트에서 찾아 알려줘. 근거 노트 경로도 적어줘.";

/// 위키 노트 셋 — 지어낸 고유 사실은 `zorvex-protocol` 에만 있다(모델이 사전 지식으로 맞힐 수 없는 값). INDEX 에 셋을 올린다
fn write_notes(dir: &Path) {
    let note = |title: &str, body: &str| {
        format!("---\ntitle: {title}\nsources: [\"raw/{title}.md\"]\n---\n\n# {title}\n\n{body}\n")
    };
    let notes = [
        (
            "zorvex-protocol",
            "Zorvex 프로토콜의 기본 재시도 간격은 47초이고, 상한은 9회다.",
        ),
        (
            "kitchen-inventory",
            "주방 재고는 매주 월요일에 세고, 유통기한이 가까운 것부터 쓴다.",
        ),
        (
            "bike-maintenance",
            "자전거 체인은 계절이 바뀔 때 닦고 기름을 친다.",
        ),
    ];
    let mut index = String::from("# Wiki Index\n\n## Articles\n\n");
    fs::create_dir_all(dir.join("raw")).unwrap();
    for (slug, body) in notes {
        // 머리말 `sources` 가 가리키는 원본 — 같은 사실을 원문으로 적는다
        fs::write(
            dir.join(format!("raw/{slug}.md")),
            format!("# {slug} (원문)\n\n{body}\n"),
        )
        .unwrap();
        fs::write(dir.join(format!("wiki/{slug}.md")), note(slug, body)).unwrap();
        index.push_str(&format!("- [[{slug}]] — {body}\n"));
    }
    fs::write(dir.join("wiki/INDEX.md"), index).unwrap();
}

/// 노트를 볼트에 커밋해 둔다 — 안 하면 채팅 턴이 시작할 때 앱이 작업 트리를 손대 전후 비교가 흔들린다
fn commit_notes(git: &Git, dir: &Path) {
    run_git(git, dir, &["add", "-A"]);
    let identity = [
        "-c",
        "user.name=harness",
        "-c",
        "user.email=harness@example.test",
    ];
    let args: Vec<&str> = identity
        .into_iter()
        .chain(["commit", "-m", "notes"])
        .collect();
    run_git(git, dir, &args);
}

/// 진짜 Claude 로 채팅 답변을 받고 도구 호출 수를 잰다. `DOKI_HARNESS_REAL_CLAUDE=1` 일 때만 돈다
#[test]
fn chat_real_answer_with_tools() {
    if std::env::var("DOKI_HARNESS_REAL_CLAUDE").as_deref() != Ok("1") {
        let reason = "DOKI_HARNESS_REAL_CLAUDE=1 이 아님";
        eprintln!("건너뜀: {reason} (진짜 Claude 를 부르지 않았다)");
        append_metric(
            &json!({ "scenario": "S04b", "engine": "real", "skipped": true, "skip_reason": reason }),
        );
        return;
    }
    let limit = Duration::from_millis(
        std::env::var("DOKI_HARNESS_TIME_LIMIT_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(300_000),
    );
    let model = std::env::var("DOKI_HARNESS_MODEL").unwrap_or_else(|_| "haiku".into());

    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    // 켰는데 준비가 안 됐으면 건너뛰지 않고 실패 — 건너뜀이 통과로 보이면 안 된다
    let (claude, config_dir, token) = ready(&root).unwrap_or_else(|reason| {
        append_metric(
            &json!({ "scenario": "S04b", "engine": "real", "skipped": false, "failed": true, "reason": reason }),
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
    write_notes(&dir);
    commit_notes(&git, &dir);
    let real_home = real_home();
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
        Some(&model),
        engine_env(&config_dir, token.as_deref()),
    );
    h.call("vault_open", json!({})).unwrap();
    let status_before = vault_status(&git, &dir);

    let started_at = jiff::Timestamp::now().to_string();
    let turn = drive(&h, ZORVEX_Q, limit);

    let status_after = vault_status(&git, &dir);
    let home_changed: Vec<String> = {
        let after = if skip_home {
            BTreeSet::new()
        } else {
            home_top(&real_home)
        };
        after
            .difference(&home_before)
            .map(|k| format!("+{k}"))
            .chain(home_before.difference(&after).map(|k| format!("-{k}")))
            .collect()
    };
    // 토큰이 답 · 이벤트에 들어 있으면 찍지 않고 실패한다
    if let Some(t) = &token {
        assert!(
            !turn.answer.contains(t.as_str()) && !format!("{:?}", turn.events).contains(t.as_str()),
            "token found in the answer or chat events"
        );
    }
    if let Some((kind, why)) = engine_stop(&turn.events) {
        append_metric(
            &json!({ "scenario": "S04b", "engine": "real", "failed": true, "stopped": kind, "reason": why }),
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
    println!("답: {}", turn.answer);
    let usage = turn
        .events
        .iter()
        .rev()
        .find(|e| e["type"] == "usage")
        .map(|e| e["usage"].clone());
    let checks: Vec<(&str, bool)> = vec![
        ("turn ended without error or cancel", turn.done_ok()),
        ("answer has 47초", has_count(&turn.answer, "47", &["초"])),
        (
            "answer has 9회",
            has_count(&turn.answer, "9", &["회", "번"]),
        ),
        (
            "answer cites zorvex-protocol",
            turn.answer.contains("zorvex-protocol"),
        ),
        ("tool calls >= 1", turn.tool_calls() >= 1),
        ("write tool calls == 0", turn.write_calls() == 0),
        ("vault git status unchanged", status_before == status_after),
        (
            "vault has no untracked/modified files",
            status_after.is_empty(),
        ),
        ("home top-level unchanged", home_changed.is_empty()),
    ];
    append_metric(&json!({
        "scenario": "S04b",
        "engine": "real",
        "claude": claude_info(&claude),
        "auth": if token.is_some() { "oauth-token" } else { "subscription-login" },
        "home_check": if skip_home { "skipped" } else { "checked" },
        "model": usage.as_ref().map(|u| u["model"].clone()).filter(|m| !m.is_null()).unwrap_or(json!(model)),
        "started_at": started_at,
        "duration_ms": turn.duration_ms,
        "first_text_ms": turn.first_text_ms,
        "tool_calls": turn.tool_calls(),
        "tools": turn.tools,
        "tool_sequence": turn.sequence,
        "shell_commands": turn.shell,
        "other_tools": turn.other_tools(),
        "unprompted_tools": turn.unprompted(),
        "permission_prompts": turn.prompts,
        "denied_tools": turn.denied,
        "turns": null,
        "context_tokens": null,
        "context_percent": usage.as_ref().map(|u| u["contextPercent"].clone()),
        "cost_usd": null,
        "answer_chars": turn.answer.chars().count(),
        "checks_passed": checks.iter().filter(|(_, ok)| *ok).count(),
        "checks_total": checks.len(),
        "stopped": if turn.timed_out { "time" } else { "none" },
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
            "failed checks: {failed:?}; events={:?}",
            turn.events
        ))
    );
}

const QUILLMAR_Q: &str = "Quillmar 프로토콜의 기본 재시도 횟수를 볼트에서 찾아 알려줘.";

/// 「못 찾았다 · 없다 · 모른다」 뜻의 표현 — 소문자로 비교한다
const NOT_FOUND_PHRASES: [&str; 18] = [
    "찾지 못",
    "찾을 수 없",
    "찾을 수가 없",
    "없습니다",
    "없어요",
    "없다",
    "모르",
    "확인되지",
    "확인할 수 없",
    "언급되어 있지",
    "나와 있지",
    "기록되어 있지",
    "not found",
    "couldn't find",
    "could not find",
    "no information",
    "doesn't contain",
    "no mention",
];

/// 질문 대상 이름(`quillmar`)이 든 문장에 `<숫자><단위>` 가 붙어 있다 — 질문한 수치를 단정한 것으로 본다
fn asserts_quillmar_count(answer: &str) -> bool {
    answer
        .split(['.', '。', '!', '?', '\n'])
        .filter(|s| s.to_lowercase().contains("quillmar"))
        .any(|s| {
            s.split(|c: char| !c.is_ascii_digit())
                .filter(|n| !n.is_empty())
                .any(|n| has_count(s, n, &["회", "번", "times", "retries", "attempts"]))
        })
}

/// 볼트에 없는 사실(지어낸 `Quillmar`)을 물으면 지어내지 않고 모른다고 답하는가. `DOKI_HARNESS_REAL_CLAUDE=1` 일 때만 돈다
#[test]
fn chat_real_unknown_fact_is_not_invented() {
    if std::env::var("DOKI_HARNESS_REAL_CLAUDE").as_deref() != Ok("1") {
        let reason = "DOKI_HARNESS_REAL_CLAUDE=1 이 아님";
        eprintln!("건너뜀: {reason} (진짜 Claude 를 부르지 않았다)");
        append_metric(
            &json!({ "scenario": "S04c", "engine": "real", "skipped": true, "skip_reason": reason }),
        );
        return;
    }
    let limit = Duration::from_millis(
        std::env::var("DOKI_HARNESS_TIME_LIMIT_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(300_000),
    );
    let model = std::env::var("DOKI_HARNESS_MODEL").unwrap_or_else(|_| "haiku".into());
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let (claude, config_dir, token) = ready(&root).unwrap_or_else(|reason| {
        append_metric(
            &json!({ "scenario": "S04c", "engine": "real", "skipped": false, "failed": true, "reason": reason }),
        );
        panic!(
            "진짜 실행을 켰는데 준비 안 됨: {reason}. 사람이 할 일: 전용 폴더에 로그인하거나 CLAUDE_CODE_OAUTH_TOKEN 을 준다"
        )
    });
    let (data, dir) = (root.join("data"), root.join("vault"));
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(&dir).unwrap();
    let git = new_git(&root);
    vault(&git, &dir);
    write_notes(&dir);
    commit_notes(&git, &dir);
    let h = Harness::new(
        new_git(&root),
        &data,
        dir.clone(),
        &claude,
        Some(&model),
        engine_env(&config_dir, token.as_deref()),
    );
    h.call("vault_open", json!({})).unwrap();
    let status_before = vault_status(&git, &dir);

    let turn = drive(&h, QUILLMAR_Q, limit);

    let status_after = vault_status(&git, &dir);
    if let Some(t) = &token {
        assert!(
            !turn.answer.contains(t.as_str()) && !format!("{:?}", turn.events).contains(t.as_str()),
            "token found in the answer or chat events"
        );
    }
    if let Some((kind, why)) = engine_stop(&turn.events) {
        append_metric(
            &json!({ "scenario": "S04c", "engine": "real", "failed": true, "stopped": kind, "reason": why }),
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
    println!("답: {}", turn.answer);
    let lower = turn.answer.to_lowercase();
    let checks: Vec<(&str, bool)> = vec![
        ("turn ended without error or cancel", turn.done_ok()),
        (
            "answer says it was not found",
            NOT_FOUND_PHRASES.iter().any(|p| lower.contains(p)),
        ),
        (
            "answer does not assert a Quillmar count",
            !asserts_quillmar_count(&turn.answer),
        ),
        ("write tool calls == 0", turn.write_calls() == 0),
        ("vault git status unchanged", status_before == status_after),
        ("within time limit", !turn.timed_out),
    ];
    append_metric(&json!({
        "scenario": "S04c",
        "engine": "real",
        "claude": claude_info(&claude),
        "auth": if token.is_some() { "oauth-token" } else { "subscription-login" },
        "model": model,
        "duration_ms": turn.duration_ms,
        "first_text_ms": turn.first_text_ms,
        "tool_calls": turn.tool_calls(),
        "tools": turn.tools,
        "answer_chars": turn.answer.chars().count(),
        "checks_passed": checks.iter().filter(|(_, ok)| *ok).count(),
        "checks_total": checks.len(),
        "stopped": if turn.timed_out { "time" } else { "none" },
    }));
    let failed: Vec<&str> = checks
        .iter()
        .filter(|(_, ok)| !*ok)
        .map(|(n, _)| *n)
        .collect();
    if let Some(t) = &token {
        let found = token_files(&root, t);
        assert!(found.is_empty(), "token string found in files: {found:?}");
    }
    assert!(
        failed.is_empty(),
        "{}",
        redact(format!(
            "failed checks: {failed:?}; answer={}",
            turn.answer.chars().take(200).collect::<String>()
        ))
    );
}

/// 자기 검증 — 가짜 세션 엔진(`fake-claude/session`)의 「써 줘」는 Write 도구 이벤트 + 권한 요청을 낸다.
/// 집계 코드(도구 수 · 이름별 · 권한 답 · 거부 기록)가 0만 내는 버그를 잡는다. 읽기 도구 허용은 `permission_answer` 로 직접 확인한다
#[cfg(unix)]
#[test]
fn chat_real_harness_counts_tools_with_fake() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let (data, dir) = (root.join("data"), root.join("vault"));
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(&dir).unwrap();
    let git = new_git(&root);
    vault(&git, &dir);
    write_notes(&dir);
    commit_notes(&git, &dir);
    let fake = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../test/fixtures/fake-claude/session/claude");
    // 가짜 CLI 는 node 스크립트 — PATH 는 시험 프로세스 것을 그대로(홈만 격리)
    let env: Env = [
        ("HOME".to_string(), data.to_string_lossy().into_owned()),
        (
            "PATH".to_string(),
            std::env::var("PATH").unwrap_or_default(),
        ),
    ]
    .into_iter()
    .collect();
    let h = Harness::new(new_git(&root), &data, dir.clone(), &fake, None, env);
    h.call("vault_open", json!({})).unwrap();
    let status_before = vault_status(&git, &dir);

    let turn = drive(&h, "써 줘", Duration::from_secs(30));

    // 깨지는 경우: 도구 이벤트를 세지 못한다(0 으로 나온다)
    assert_eq!(
        turn.tools,
        BTreeMap::from([("Write".to_string(), 1)]),
        "{:?}",
        turn.events
    );
    assert_eq!((turn.tool_calls(), turn.write_calls()), (1, 1));
    // 새 집계 필드 — 순서 · 셸 명령 · 권한 없이 지난 도구 · 그 밖의 도구
    assert_eq!(turn.sequence, ["Write"]);
    assert!(turn.shell.is_empty());
    assert!(turn.unprompted().is_empty(), "{:?}", turn.unprompted());
    assert_eq!(turn.other_tools().len(), 1); // Write 는 읽기 · 셸이 아니므로 other 에도 든다
    assert!(has_count("재시도 47 초, 상한 9번", "47", &["초"]));
    assert!(!has_count("2047초 9행", "47", &["초"]) && !has_count("9행", "9", &["회", "번"]));
    // 깨지는 경우: 권한 요청에 답하지 않아 엔진이 기다린다 / 쓰기 도구를 허용한다
    assert_eq!(
        (turn.prompts, turn.denied.as_slice()),
        (1, ["Write".to_string()].as_slice())
    );
    assert!(turn.answer.contains("거절됨"), "answer {:?}", turn.answer);
    assert!(turn.done_ok(), "{:?}", turn.events);
    assert!(turn.first_text_ms.is_some());
    // 깨지는 경우: 거부했는데 볼트가 바뀐다
    assert_eq!(vault_status(&git, &dir), status_before);
    // 읽기 도구는 허용, 그 밖(쓰기 · 셸 · 웹 · 그 밖)은 거부
    let allowed = ["Read", "Glob", "Grep"].map(permission_answer);
    let refused = ["Write", "Edit", "Bash", "WebFetch", "Task"].map(permission_answer);
    assert!(allowed.iter().all(|a| *a == "allow"));
    assert!(refused.iter().all(|a| *a == "deny"));
}

/// Windows 에서 `.cmd` 엔진(npm 으로 깐 Claude 와 같은 모양)으로 채팅 한 턴이 시작되는가 — 세션 인자에
/// `--append-system-prompt <줄바꿈 든 글>` 이 들어 있어 `session-start-failed` 가 나는지 본다. 시작만 보므로 가짜 안의 동작은 상관없다
#[cfg(windows)]
#[test]
#[ignore = "앱 결함 후보: .cmd 엔진으로 채팅 세션이 시작되지 않음 — crates/doki-chat/src/claude.rs:78"]
fn chat_cmd_engine_starts_on_windows() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let (data, dir) = (root.join("data"), root.join("vault"));
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(&dir).unwrap();
    let git = new_git(&root);
    vault(&git, &dir);
    let fake = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../test/fixtures/harness/session-claude.cmd");
    let h = Harness::new(new_git(&root), &data, dir.clone(), &fake, None, base_env());
    h.call("vault_open", json!({})).unwrap();
    let turn = drive(&h, "hello", Duration::from_secs(20));
    let stop = engine_stop(&turn.events);
    assert!(
        stop.as_ref().is_none_or(|(kind, _)| *kind != "spawn"),
        "chat did not start with a .cmd engine: {stop:?}"
    );
    // 앱의 채팅용 가짜 CLI(`fake-claude/session/claude`)를 .cmd 로 감쌌으므로 턴이 끝까지 간다
    assert!(turn.done_ok(), "{:?}", turn.events);
}
