//! 하네스 환경 시험 — 요구 1(볼트 시작점: 외부 · 내부), 2(파일 감시), 3(Claude 작업 폴더 = 볼트 루트).
//! 가짜 claude · 임시 폴더 · 로컬 bare 만 쓴다(네트워크 · 진짜 Claude 없음). 지표 한 줄은 `harness_s01.rs` 와 같은 JSON Lines 이다
//! (`DOKI_HARNESS_RUNS`, 없으면 임시 폴더의 `runs.jsonl`).
//! 가짜 엔진은 unix 에서 sh, Windows 에서 node + .cmd 이다. `env_vault_internal`(로컬 bare + `insteadOf`)은 경로를 `git_path` 로 git 이 읽는 꼴로 바꿔 Windows 에서도 돈다(Windows 는 CI 로 확인 예정). ui-hangul-ignore: 테스트 주석

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use doki_cli::resolve::Env;
use doki_git::{Git, GitRuntime, SpawnOpts, host_target};
use doki_github::{Endpoints, MemoryStore};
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

/// 감시 알림을 기다리는 한도(동작 하나당)
const WATCH_LIMIT: Duration = Duration::from_secs(5);

fn fake_e2e() -> PathBuf {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test/fixtures");
    // Windows 는 sh 가짜 대신 node 판(`harness/fake-engine.mjs`)의 .cmd 진입점
    if cfg!(windows) {
        base.join("harness/e2e-claude.cmd")
    } else {
        base.join("fake-claude/e2e/claude")
    }
}

/// 실행 때의 작업 폴더를 `FAKE_CLAUDE_CWD_LOG` 에 남기는 가짜
fn cwd_engine() -> PathBuf {
    let name = if cfg!(windows) {
        "cwd-claude.cmd"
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

/// git 인자 · 설정 값에 쓸 경로 — Windows 의 `\\?\` 접두를 떼고 `\` 를 `/` 로 바꾼다(`C:/..` 꼴이면 git 이 읽는다.
/// 설정 값의 `\` 는 이스케이프라 그대로 쓰면 깨진다). unix 경로는 그대로다
fn git_path(p: &Path) -> String {
    let s = p.to_string_lossy();
    s.strip_prefix(r"\\?\").unwrap_or(&s).replace('\\', "/")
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
    /// `data` = 앱 데이터 폴더, `pick` = 열 보관함, `extra_env` = 엔진에 넘길 환경변수
    fn new(
        git: Git,
        data: &Path,
        pick: PathBuf,
        engine: &Path,
        extra_env: &[(&str, &Path)],
    ) -> Self {
        Self::build(git, data, pick, engine, extra_env, false)
    }

    /// `signed_in` = 가짜 토큰으로 로그인한 상태(주소로 받기는 로그인이 앞선다). GitHub API 는 닫힌 로컬 포트라 네트워크로 안 나간다
    fn build(
        git: Git,
        data: &Path,
        pick: PathBuf,
        engine: &Path,
        extra_env: &[(&str, &Path)],
        signed_in: bool,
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
        let state = if signed_in {
            state.with_github(
                Endpoints::new("http://127.0.0.1:9", "http://127.0.0.1:9"),
                Arc::new(MemoryStore::with("test-token")),
            )
        } else {
            state
        };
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

    /// 실제 엔드포인트 · 토큰으로 로그인한 앱 — `env_vault_internal_github` 만 쓴다
    fn build_with(
        git: Git,
        data: &Path,
        pick: PathBuf,
        engine: &Path,
        endpoints: Endpoints,
        store: Arc<MemoryStore>,
    ) -> Self {
        fs::create_dir_all(data).unwrap();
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
        .with_folder_picker(move || Some(pick.clone()))
        .with_github(endpoints, store);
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

    /// 지금까지 온 `wiki:changed` 알림의 경로들(묶음마다 한 항목)
    fn changed(&self) -> Vec<Vec<String>> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| e == events::WIKI_CHANGED)
            .map(|(_, p)| {
                p.as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str().unwrap().to_string())
                    .collect()
            })
            .collect()
    }

    /// 지금까지 온 wiki:changes(경로별 종류) 알림 — 고정한 main 에는 이 이벤트가 없다(문자열로 받는다)
    fn change_kinds(&self) -> Vec<(String, String, Option<bool>)> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| e == "wiki:changes")
            .flat_map(|(_, p)| p.as_array().cloned().unwrap_or_default())
            .map(|c| {
                (
                    c["path"].as_str().unwrap_or_default().replace('\\', "/"),
                    c["kind"].as_str().unwrap_or_default().to_string(),
                    c["isDir"].as_bool(),
                )
            })
            .collect()
    }

    fn clear_changed(&self) {
        self.events
            .lock()
            .unwrap()
            .retain(|(e, _)| e != events::WIKI_CHANGED && e != "wiki:changes");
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

fn append_metric(path: &Path, line: &Value) {
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap();
    writeln!(f, "{line}").unwrap();
}

/// 임시 루트 + 데이터 폴더(`data`) 아래가 아닌 자리의 볼트 폴더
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
    append_metric(
        &s.metrics,
        &json!({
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
        }),
    );
}

/// 폴더 안 파일 목록(`.git` 제외) — 볼트 안에 앱 데이터가 새는지 본다
fn files_under(dir: &Path) -> Vec<String> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.file_name().is_some_and(|n| n == ".git") {
                continue;
            }
            out.push(p.strip_prefix(base).unwrap().to_string_lossy().into_owned());
            if p.is_dir() {
                walk(base, &p, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

/// 폴더 안 모든 파일의 경로 → 내용 — 열기 전후 앱이 쓴 것을 가른다
fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    files_under(dir)
        .into_iter()
        .filter_map(|rel| fs::read(dir.join(&rel)).ok().map(|b| (rel, b)))
        .collect()
}

/// 요구 1 외부 — 이미 클론돼 있는 폴더(git 저장소)를 그대로 연다. 데이터 폴더는 따로다
#[test]
fn env_vault_external() {
    let (s, t0, at) = (
        scratch(),
        Instant::now(),
        jiff::Timestamp::now().to_string(),
    );
    let (data, dir) = (s.root.join("data"), s.root.join("knowledge"));
    fs::create_dir_all(&dir).unwrap();
    let git = new_git(&s.root);
    vault(&git, &dir);
    let before = files_under(&dir);
    let h = Harness::new(new_git(&s.root), &data, dir.clone(), &fake_e2e(), &[]);
    let data_before = snapshot(&data);
    let status = h.call("vault_open", json!({})).unwrap();

    // 깨지는 경우: 앱이 고른 폴더가 아닌 다른 폴더(복사본 · 하위 폴더)를 연다
    let opened = status["vaultDir"]
        .as_str()
        .map(|p| fs::canonicalize(p).unwrap());
    let is_dir = opened.as_deref() == Some(dir.as_path());
    assert!(is_dir, "{status}");
    // 깨지는 경우: 열기만 했는데 앱이 볼트에 파일을 만들거나 지운다(설정 · 상태가 볼트로 샌다)
    let no_leak = files_under(&dir) == before;
    assert!(
        no_leak,
        "vault files changed by open: {:?} -> {:?}",
        before,
        files_under(&dir)
    );
    // 깨지는 경우: 앱이 연 기록(마지막 볼트)을 데이터 폴더에 안 쓴다 — 새 파일이 없고 바뀐 파일도 없다
    let data_after = snapshot(&data);
    let wrote: Vec<&String> = data_after
        .iter()
        .filter(|(k, v)| data_before.get(*k) != Some(*v))
        .map(|(k, _)| k)
        .collect();
    assert!(!wrote.is_empty(), "app wrote nothing under the data folder");
    // 깨지는 경우: 쓴 설정에 연 볼트 경로가 없다(다음 실행에 같은 볼트를 못 연다)
    let saved = String::from_utf8_lossy(&data_after["settings.json"]).into_owned();
    // 설정은 JSON 이라 Windows 경로의 `\` 가 `\\` 로 적힌다 — 이스케이프한 꼴로 찾고 `\\?\` 접두사 없는 꼴도 받는다
    let plain = dir.to_str().unwrap();
    let escaped = |p: &str| {
        serde_json::to_string(p)
            .unwrap()
            .trim_matches('"')
            .to_string()
    };
    let remembered = saved.contains(&escaped(plain))
        || saved.contains(&escaped(plain.trim_start_matches(r"\\?\")));
    assert!(remembered, "settings.json lacks the vault dir: {saved}");
    metric(
        &s,
        "ENV1-external",
        t0,
        &at,
        &[
            ("opened = that folder", is_dir),
            ("vault untouched", no_leak),
            ("data folder written", !wrote.is_empty() && remembered),
        ],
    );
}

/// 요구 1 내부 — 앱의 `vault_import`(주소 → 받을 곳 고르기 → 클론 → 열기)로 앱 데이터 폴더 아래에 클론해 연다.
/// 받을 곳 고르기는 시험이 끼운 `with_folder_picker` 가 창 없이 넘긴다. GitHub 주소는 git `insteadOf` 로 로컬 bare 에 잇는다
#[test]
fn env_vault_internal() {
    let (s, t0, at) = (
        scratch(),
        Instant::now(),
        jiff::Timestamp::now().to_string(),
    );
    let (data, origin) = (s.root.join("data"), s.root.join("origin"));
    let url = "https://github.com/acme/team.git";
    fs::create_dir_all(&origin).unwrap();
    let git = new_git(&s.root);
    vault(&git, &origin);
    let bare = s.root.join("origin.git");
    git.run(
        &s.root,
        &["init", "-q", "--bare", "-b", "main", "origin.git"],
    )
    .unwrap();
    git.spawn(
        &origin,
        &["push", "-q", &git_path(&bare), "main:main"],
        &SpawnOpts::default(),
    )
    .unwrap();
    let head = git.run(&origin, &["rev-parse", "HEAD"]).unwrap();

    // 받을 곳 = 데이터 폴더 아래 `vaults`
    let parent = data.join("vaults");
    fs::create_dir_all(&parent).unwrap();
    // `new_git` 가 이 설정 파일을 비우므로 git 을 만든 뒤에 주소 바꾸기를 적는다
    let app_git = new_git(&s.root);
    fs::write(
        s.root.join("empty.gitconfig"),
        format!("[url \"{}\"]\n\tinsteadOf = {url}\n", git_path(&bare)),
    )
    .unwrap();
    let h = Harness::build(app_git, &data, parent.clone(), &fake_e2e(), &[], true);
    let status = h.call("vault_import", json!({ "url": url })).unwrap();

    let cloned = status["vaultDir"]
        .as_str()
        .map(|p| fs::canonicalize(p).unwrap());
    // 깨지는 경우: 받기가 실패하거나 다른 곳으로 받아 연 볼트가 없다
    let cloned = cloned.unwrap_or_else(|| panic!("no vault opened: {status}"));
    // 깨지는 경우: 클론된 볼트 루트가 데이터 폴더 밖이다(실행 파일 쪽 · 문서 폴더에 받는다)
    let under = cloned.starts_with(&data);
    assert!(under, "{cloned:?} not under {data:?}");
    // 깨지는 경우: 원본이 아닌 내용을 받았다(HEAD 커밋이 다르다)
    let same = git.run(&cloned, &["rev-parse", "HEAD"]).unwrap() == head;
    assert!(same, "clone HEAD != origin HEAD {head}");
    // 깨지는 경우: 받은 폴더가 아닌 다른 폴더를 열었다 — 연 루트 = 클론 경로(데이터 폴더 아래 `team`)
    let is_clone = cloned == parent.join("team");
    assert!(is_clone, "{cloned:?}");
    // 깨지는 경우: 실행 파일이 데이터 폴더 안에 있다(실행 파일과 데이터가 섞임)
    let exe = std::env::current_exe().unwrap();
    let apart = !exe.starts_with(&data);
    assert!(apart, "exe {exe:?} inside data {data:?}");
    metric(
        &s,
        "ENV1-internal",
        t0,
        &at,
        &[
            ("under data", under),
            ("same HEAD", same),
            ("opened = clone", is_clone),
            ("exe apart", apart),
        ],
    );
}

/// 요구 1 내부(실제 GitHub) — `DOKI_HARNESS_GH_TOKEN` · `DOKI_HARNESS_GH_REPO`(`owner/name`)가 둘 다 있을 때만 돈다.
/// `env_vault_internal` 과 같은 길(`vault_import` → 받을 곳 고르기 → 클론 → 열기)을 `insteadOf` · 닫힌 포트 없이 github.com 으로 탄다. 읽기(클론)만 한다.
/// 토큰은 시험용 `MemoryStore` 에만 넣고 어디에도 찍지 않는다
#[test]
fn env_vault_internal_github() {
    let (Some(token), Some(repo)) = (
        std::env::var("DOKI_HARNESS_GH_TOKEN")
            .ok()
            .filter(|v| !v.is_empty()),
        std::env::var("DOKI_HARNESS_GH_REPO")
            .ok()
            .filter(|v| !v.is_empty()),
    ) else {
        eprintln!("건너뜀: 환경변수 없음");
        append_metric(
            &scratch().metrics,
            &json!({ "scenario": "ENV1-internal-github", "skipped": true }),
        );
        return;
    };
    let (s, t0, at) = (
        scratch(),
        Instant::now(),
        jiff::Timestamp::now().to_string(),
    );
    let data = s.root.join("data");
    let url = format!("https://github.com/{repo}");
    let parent = data.join("vaults");
    fs::create_dir_all(&parent).unwrap();
    // 빈 설정 파일 위에 실제 github.com 으로 간다(`insteadOf` 없음). 토큰은 앱의 토큰 자리(MemoryStore)
    let app_git = new_git(&s.root);
    let h = Harness::build_with(
        app_git,
        &data,
        parent.clone(),
        &fake_e2e(),
        Endpoints::default(),
        Arc::new(MemoryStore::with(&token)),
    );
    let status = h.call("vault_import", json!({ "url": url })).unwrap();

    // 비교용 — 비공개 저장소라 `ls-remote` 도 인증이 필요하다. 앱과 같은 길(`Git` 의 토큰 자리 → env 헤더)로 묻는다
    let git = new_git(&s.root);
    let tok = token.clone();
    git.set_token_source(Arc::new(move || Some(tok.clone())));
    let ls = git
        .spawn(&s.root, &["ls-remote", &url, "HEAD"], &SpawnOpts::default())
        .unwrap();
    let remote_head = ls.stdout.split_whitespace().next().unwrap().to_string();
    let name = repo.rsplit('/').next().unwrap();
    let dest = parent.join(name);
    let opened = status["vaultDir"]
        .as_str()
        .map(|p| fs::canonicalize(p).unwrap());
    // 깨지는 경우: 토큰이 파일에 남는다(주소 · git 설정 · 설정 파일)
    fn has(dir: &Path, needle: &str) -> bool {
        fs::read_dir(dir).unwrap().flatten().any(|e| {
            let p = e.path();
            if p.is_dir() {
                has(&p, needle)
            } else {
                fs::read(&p).is_ok_and(|b| String::from_utf8_lossy(&b).contains(needle))
            }
        })
    }
    let leaked = |dir: &Path| has(dir, &token);
    let no_leak = !leaked(&data);
    assert!(no_leak, "token found under data folder");
    match opened {
        Some(cloned) => {
            let under = cloned.starts_with(&data);
            assert!(under, "{cloned:?} not under {data:?}");
            let origin = git.run(&cloned, &["config", "remote.origin.url"]).unwrap();
            let origin_ok = origin.contains(&format!("github.com/{repo}"))
                && !origin.contains(token.as_str())
                && !origin.contains('@');
            assert!(origin_ok, "origin url {origin}");
            let same = git.run(&cloned, &["rev-parse", "HEAD"]).unwrap().trim() == remote_head;
            assert!(same, "clone HEAD != ls-remote HEAD {remote_head}");
            let is_clone = cloned == fs::canonicalize(&dest).unwrap();
            assert!(is_clone, "{cloned:?}");
            metric(
                &s,
                "ENV1-internal-github",
                t0,
                &at,
                &[
                    ("under data", under),
                    ("origin = repo, no token", origin_ok),
                    ("same HEAD", same),
                    ("opened = clone", is_clone),
                    ("no token on disk", no_leak),
                ],
            );
        }
        None => {
            // 앱이 열기를 거부했다 — 거부 응답과 뒷정리를 그대로 단언한다(받은 폴더가 남지 않는다)
            let error = status["error"].clone();
            eprintln!("앱 응답 error = {error}");
            let rejected = error["code"] == "clone" && error["reason"]["kind"] == "not-vault";
            assert!(rejected, "no vault and no error: {status}");
            let cleaned = !dest.exists();
            assert!(cleaned, "rejected clone left at {dest:?}");
            metric(
                &s,
                "ENV1-internal-github",
                t0,
                &at,
                &[
                    ("rejected with error", rejected),
                    ("clone removed", cleaned),
                    ("no token on disk", no_leak),
                ],
            );
        }
    }
}

/// 요구 2 — 파일 생성 · 수정 · 삭제, 폴더 생성 · 삭제를 앱의 감시(`wiki:changed`)가 알린다.
/// 고정한 main 은 바뀐 경로만 알린다. 종류(`wiki:changes`)를 알리는 고친 앱은 `DOKI_HARNESS_EXPECT_WATCH_KIND=1` 로 다섯 동작 모두를 강제한다
#[test]
fn env_watch_crud() {
    let (s, t0, at) = (
        scratch(),
        Instant::now(),
        jiff::Timestamp::now().to_string(),
    );
    let (data, dir) = (s.root.join("data"), s.root.join("vault"));
    fs::create_dir_all(&dir).unwrap();
    let git = new_git(&s.root);
    vault(&git, &dir);
    // 수정 · 삭제 대상은 감시를 걸기 전에 미리 둔다
    fs::write(dir.join("wiki/env-b.md"), "b\n").unwrap();
    fs::write(dir.join("wiki/env-c.md"), "c\n").unwrap();
    fs::create_dir(dir.join("wiki/env-e")).unwrap();
    age(&[
        &dir.join("wiki/env-b.md"),
        &dir.join("wiki/env-c.md"),
        &dir.join("wiki/env-e"),
    ]);
    let h = Harness::new(new_git(&s.root), &data, dir.clone(), &fake_e2e(), &[]);
    h.call("vault_open", json!({})).unwrap();
    drain(&h, &dir);
    let (a, bb, c, d, e) = (
        dir.join("wiki/env-a.md"),
        dir.join("wiki/env-b.md"),
        dir.join("wiki/env-c.md"),
        dir.join("wiki/env-d"),
        dir.join("wiki/env-e"),
    );
    type Act<'a> = Box<dyn Fn() + 'a>;
    // 동작마다 다른 경로 — 앞 동작의 늦은 알림으로는 통과할 수 없다
    let steps: Vec<(&str, &str, &str, bool, Act)> = vec![
        (
            "file create",
            "wiki/env-a.md",
            "created",
            false,
            Box::new(|| fs::write(&a, "a\n").unwrap()),
        ),
        (
            "file modify",
            "wiki/env-b.md",
            "modified",
            false,
            Box::new(|| fs::write(&bb, "b\nb2\n").unwrap()),
        ),
        (
            "file delete",
            "wiki/env-c.md",
            "removed",
            false,
            Box::new(|| fs::remove_file(&c).unwrap()),
        ),
        (
            "dir create",
            "wiki/env-d",
            "created",
            true,
            Box::new(|| fs::create_dir(&d).unwrap()),
        ),
        (
            "dir delete",
            "wiki/env-e",
            "removed",
            true,
            Box::new(|| fs::remove_dir(&e).unwrap()),
        ),
    ];
    let mut checks: Vec<(&str, bool)> = Vec::new();
    // 종류 알림(`wiki:changes`)이 한 번이라도 왔나 — 고정한 main 에는 없다
    let mut kinds_seen = false;
    let mut got_per_step: Vec<(&str, bool)> = Vec::new();
    let expect_kinds = std::env::var("DOKI_HARNESS_EXPECT_WATCH_KIND").as_deref() == Ok("1");
    for (name, rel, want_kind, want_dir, act) in &steps {
        h.clear_changed();
        let started = Instant::now();
        act();
        let hit = loop {
            if h.changed()
                .iter()
                .flatten()
                .any(|p| p.replace('\\', "/") == *rel)
            {
                break true;
            }
            if started.elapsed() > WATCH_LIMIT {
                break false;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        // 깨지는 경우: 이 동작의 경로가 한도 안에 알림으로 오지 않는다(감시가 죽었거나 필터가 경로를 삼킨다)
        assert!(
            hit,
            "{name}: no wiki:changed with {rel} within {WATCH_LIMIT:?}; got {:?}",
            h.changed()
        );
        checks.push((name, hit));
        // 종류가 있으면 동작이 기대한 종류와 같아야 한다(창이 갈라져 뒤이은 수정이 더 올 수 있어 이 동작의 첫 종류 알림을 본다)
        let got_kind = || {
            h.change_kinds()
                .into_iter()
                .filter(|(p, _, _)| p == rel)
                .map(|(_, k, d)| (k, d))
                .next()
        };
        let want = (want_kind.to_string(), Some(*want_dir));
        let until = Instant::now() + Duration::from_millis(1500);
        while got_kind().is_none() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        // 환경변수가 1이면 다섯 동작 각각의 종류 알림이 한도 안에 와야 한다. 아니면 종류 알림이 있는 버전만 값을 비교한다
        let got = got_kind();
        if let Some(k) = &got {
            kinds_seen = true;
            assert_eq!(
                *k,
                want,
                "{name}: wrong change kind for {rel}; want {want:?}, got {k:?}; all kinds {:?}",
                h.change_kinds()
            );
        }
        // 종류를 알리는 버전이면 다섯 동작 모두에 와야 한다 — 몇 개만 오는 중간 상태를 통과시키지 않는다
        got_per_step.push((name, got.is_some()));
        assert!(
            got.is_some() || !expect_kinds,
            "{name}: DOKI_HARNESS_EXPECT_WATCH_KIND=1 but no wiki:changes kind for {rel} within 1.5s; got {:?}",
            h.change_kinds()
        );
    }
    assert!(
        !kinds_seen || got_per_step.iter().all(|(_, got)| *got),
        "wiki:changes came for some actions only: {got_per_step:?}"
    );
    println!("watch_kinds: {kinds_seen}");
    append_metric(
        &s.metrics,
        &json!({ "scenario": "ENV2-watch", "watch_kinds": kinds_seen }),
    );
    metric(&s, "ENV2-watch", t0, &at, &checks);
}

/// 감시 시험 공통 — 동작 하나를 하고 `wanted`(경로, 종류, 폴더 여부) 모두가 `wiki:changed` 로 온 뒤,
/// 종류 알림(`wiki:changes`)의 첫 종류가 맞는지 본다. 종류 알림이 없는 고정 main 은 경로만 본다
/// (`DOKI_HARNESS_EXPECT_WATCH_KIND=1` 이면 종류 알림이 한도 안에 와야 한다)
fn watch_step(h: &Harness, name: &str, wanted: &[(&str, &str, bool)], act: impl FnOnce()) {
    h.clear_changed();
    let started = Instant::now();
    act();
    let paths_seen = || {
        let seen: Vec<String> = h
            .changed()
            .into_iter()
            .flatten()
            .map(|p| p.replace('\\', "/"))
            .collect();
        wanted
            .iter()
            .all(|(rel, _, _)| seen.iter().any(|p| p == rel))
    };
    while !paths_seen() {
        assert!(
            started.elapsed() <= WATCH_LIMIT,
            "{name}: no wiki:changed with all of {:?} within {WATCH_LIMIT:?}; got {:?}",
            wanted.iter().map(|w| w.0).collect::<Vec<_>>(),
            h.changed()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    let first_kind = |rel: &str| {
        h.change_kinds()
            .into_iter()
            .find(|(p, _, _)| p == rel)
            .map(|(_, k, d)| (k, d))
    };
    let expect_kinds = std::env::var("DOKI_HARNESS_EXPECT_WATCH_KIND").as_deref() == Ok("1");
    for (rel, kind, dir) in wanted {
        let until = Instant::now() + Duration::from_millis(1500);
        while first_kind(rel).is_none() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        match first_kind(rel) {
            Some(got) => assert_eq!(
                got,
                (kind.to_string(), Some(*dir)),
                "{name}: wrong change kind for {rel}; all kinds {:?}",
                h.change_kinds()
            ),
            None => assert!(
                !expect_kinds,
                "{name}: DOKI_HARNESS_EXPECT_WATCH_KIND=1 but no wiki:changes kind for {rel} within 1.5s; got {:?}",
                h.change_kinds()
            ),
        }
    }
}

/// 알림이 잠잠해질 때까지 기다린다(0.7초 동안 새 이벤트가 없으면 끝, 한도 5초) — 앞 동작의 늦은 알림이 다음 동작에 섞이지 않게
fn settle(h: &Harness) {
    let count = || h.events.lock().unwrap().len();
    let (started, mut last, mut since) = (Instant::now(), count(), Instant::now());
    while since.elapsed() < Duration::from_millis(700) && started.elapsed() < Duration::from_secs(5)
    {
        std::thread::sleep(Duration::from_millis(50));
        let now = count();
        if now != last {
            (last, since) = (now, Instant::now());
        }
    }
}

/// 감시를 걸기 전에 만든 파일이 충분히 묵을 때까지 기다린다 — 앱은 감시 시작 50ms 앞(`BIRTH_SLACK`) 안에 태어난 파일의 첫 변경을
/// `created` 로 알릴 수 있다(`crates/doki-vault/src/watch.rs` 의 알려진 대가). 시험이 그 경계에 걸리지 않게 탄생 뒤 250ms 를 둔다
fn age(paths: &[&Path]) {
    for p in paths {
        let born = fs::metadata(p).and_then(|m| m.created()).ok();
        while born.is_some_and(|b| b.elapsed().unwrap_or_default() < Duration::from_millis(250)) {
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

/// 감시를 건 직후 흘려보낸다 — 감시 전에 만든 파일의 늦은 이벤트(FSEvents)가 첫 동작의 알림에 섞여 종류가 `created` 로 나가지 않게.
/// 이벤트는 일어난 순서로 오므로 표식 파일의 `wiki:changed` 가 오면 그 앞의 변경은 이미 지나갔다
fn drain(h: &Harness, dir: &Path) {
    fs::write(dir.join("wiki/env-ready.md"), "").unwrap();
    let started = Instant::now();
    while !h
        .changed()
        .iter()
        .flatten()
        .any(|p| p.replace('\\', "/") == "wiki/env-ready.md")
    {
        assert!(
            started.elapsed() <= WATCH_LIMIT,
            "drain: no marker within {WATCH_LIMIT:?}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    settle(h);
}

/// 감시를 건 볼트(스크래치 아래 `vault`)와 하네스
fn watched_vault(s: &Scratch) -> (Harness, PathBuf) {
    let dir = s.root.join("vault");
    fs::create_dir_all(&dir).unwrap();
    vault(&new_git(&s.root), &dir);
    let h = Harness::new(
        new_git(&s.root),
        &s.root.join("data"),
        dir.clone(),
        &fake_e2e(),
        &[],
    );
    h.call("vault_open", json!({})).unwrap();
    drain(&h, &dir);
    (h, dir)
}

/// 위키화 · 확정은 hold 중 파일을 쓰고 커밋한다 — 그 구간에서 생긴 파일의 뒤이은 수정 · 삭제가 `created`/알림 누락이 되던 결함.
/// 앱의 위키화 · 확정 명령은 무거워(엔진 · 검토 상태 필요) 쓰지 않고, 감시 중인 볼트에 파일을 쓴 직후 `git add` · `git commit` 을 잇는다.
/// 한계: 앱이 거는 hold(활동 잠금)를 만들지 못해 「쓰기와 커밋이 한 묶음에 든다」만 재현한다 — hold 자체는 `crates/doki-vault` 통합 시험이 본다
#[test]
fn env_watch_after_commit_window() {
    let (s, t0, at) = (
        scratch(),
        Instant::now(),
        jiff::Timestamp::now().to_string(),
    );
    let (h, dir) = watched_vault(&s);
    let git = new_git(&s.root);
    let rel = "wiki/env-commit.md";
    fs::write(dir.join(rel), "a\n").unwrap();
    git.run(&dir, &["add", "-A"]).unwrap();
    git.run(
        &dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            "window",
        ],
    )
    .unwrap();
    settle(&h);
    watch_step(
        &h,
        "modify after commit",
        &[(rel, "modified", false)],
        || fs::write(dir.join(rel), "a\nb\n").unwrap(),
    );
    settle(&h);
    watch_step(
        &h,
        "delete after commit",
        &[(rel, "removed", false)],
        || fs::remove_file(dir.join(rel)).unwrap(),
    );
    metric(
        &s,
        "ENV2-watch-commit-window",
        t0,
        &at,
        &[("modify and delete kinds", true)],
    );
}

/// 폴더를 통째로 지우면 폴더와 자식 파일 둘이 모두 `removed` 여야 한다(자식 알림이 빠지던 결함)
#[test]
fn env_watch_folder_removed() {
    let (s, t0, at) = (
        scratch(),
        Instant::now(),
        jiff::Timestamp::now().to_string(),
    );
    let dir = s.root.join("vault");
    fs::create_dir_all(&dir).unwrap();
    vault(&new_git(&s.root), &dir);
    fs::create_dir(dir.join("wiki/env-gone")).unwrap();
    fs::write(dir.join("wiki/env-gone/one.md"), "1\n").unwrap();
    fs::write(dir.join("wiki/env-gone/two.md"), "2\n").unwrap();
    age(&[
        &dir.join("wiki/env-gone/one.md"),
        &dir.join("wiki/env-gone/two.md"),
    ]);
    let h = Harness::new(
        new_git(&s.root),
        &s.root.join("data"),
        dir.clone(),
        &fake_e2e(),
        &[],
    );
    h.call("vault_open", json!({})).unwrap();
    drain(&h, &dir);
    watch_step(
        &h,
        "folder remove",
        &[
            ("wiki/env-gone", "removed", true),
            ("wiki/env-gone/one.md", "removed", false),
            ("wiki/env-gone/two.md", "removed", false),
        ],
        || fs::remove_dir_all(dir.join("wiki/env-gone")).unwrap(),
    );
    metric(
        &s,
        "ENV2-watch-folder-removed",
        t0,
        &at,
        &[("folder and children removed", true)],
    );
}

/// 이름을 바꾸면 옛 경로 `removed`, 새 경로 `created` 여야 한다(새 경로가 `modified` 로 나가던 결함)
#[test]
fn env_watch_rename() {
    let (s, t0, at) = (
        scratch(),
        Instant::now(),
        jiff::Timestamp::now().to_string(),
    );
    let dir = s.root.join("vault");
    fs::create_dir_all(&dir).unwrap();
    vault(&new_git(&s.root), &dir);
    fs::write(dir.join("wiki/env-old.md"), "r\n").unwrap();
    age(&[&dir.join("wiki/env-old.md")]);
    let h = Harness::new(
        new_git(&s.root),
        &s.root.join("data"),
        dir.clone(),
        &fake_e2e(),
        &[],
    );
    h.call("vault_open", json!({})).unwrap();
    drain(&h, &dir);
    watch_step(
        &h,
        "rename",
        &[
            ("wiki/env-old.md", "removed", false),
            ("wiki/env-new.md", "created", false),
        ],
        || fs::rename(dir.join("wiki/env-old.md"), dir.join("wiki/env-new.md")).unwrap(),
    );
    metric(
        &s,
        "ENV2-watch-rename",
        t0,
        &at,
        &[("old removed, new created", true)],
    );
}

/// 요구 3 — 엔진(가짜 claude)이 도는 작업 폴더가 볼트 루트다. 위키화 한 번을 돌려 엔진이 남긴 작업 폴더를 본다
#[test]
fn env_claude_cwd() {
    let (s, t0, at) = (
        scratch(),
        Instant::now(),
        jiff::Timestamp::now().to_string(),
    );
    let (data, dir) = (s.root.join("data"), s.root.join("vault"));
    fs::create_dir_all(&dir).unwrap();
    let git = new_git(&s.root);
    vault(&git, &dir);
    let clipping =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test/fixtures/harness/clipping-s01.md");
    fs::copy(&clipping, dir.join("Clippings/back-pressure.md")).unwrap();
    let log = s.root.join("engine-cwd.log");
    let h = Harness::new(
        new_git(&s.root),
        &data,
        dir.clone(),
        &cwd_engine(),
        &[("FAKE_CLAUDE_CWD_LOG", &log)],
    );
    h.call("vault_open", json!({})).unwrap();
    let outcome = h.call("ingest_start", json!({})).unwrap();
    assert_eq!(outcome["status"], "succeeded", "{outcome}");

    let seen = fs::read_to_string(&log).unwrap_or_default();
    let cwds: Vec<PathBuf> = seen.lines().map(|l| fs::canonicalize(l).unwrap()).collect();
    // 깨지는 경우: 엔진이 한 번도 안 돌았다(가짜 엔진이 안 불렸다)
    let ran = !cwds.is_empty();
    assert!(ran, "engine never ran");
    // 깨지는 경우: 엔진이 볼트 루트가 아닌 폴더(앱 실행 폴더 · 데이터 폴더 · 임시 작업 폴더)에서 돈다
    let at_root = cwds.iter().all(|c| *c == dir);
    assert!(at_root, "engine cwd {cwds:?} != vault {dir:?}");
    metric(
        &s,
        "ENV3-cwd",
        t0,
        &at,
        &[("engine ran", ran), ("cwd is vault root", at_root)],
    );
}
