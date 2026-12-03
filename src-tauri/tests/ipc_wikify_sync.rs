//! 위키화 직전 팀 받기(AC-4·AC-5) — 팀 저장소를 로컬 bare 로 단 보관함에서 ingest_start 를 불러, 받기가 안 되면
//! 작업 브랜치 없이 sync-needed 로 멈추고, 받을 게 있으면 받은 커밋 위에서 작업 브랜치를 만드는지 본다.
//! 가짜 CLI 가 sh 스크립트라 unix 에서만 돈다. ui-hangul-ignore: 테스트 주석
#![cfg(unix)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use doki_cli::resolve::Env;
use doki_git::{Git, GitRuntime, SpawnOpts, host_target};
use doki_lib::{AppInfo, AppState, events, specta_builder};
use doki_settings::SettingsStore;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Manager, WebviewWindow, WebviewWindowBuilder};

type Seen = Arc<Mutex<Vec<(String, Value)>>>;

fn fake_e2e() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test/fixtures/fake-claude/e2e/claude")
}

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources/git")
        .join(host_target());
    let empty = std::env::temp_dir().join("doki-ipc-wikify-sync-empty.gitconfig");
    fs::write(&empty, "").unwrap();
    let mut base: BTreeMap<String, String> = std::env::vars().collect();
    base.retain(|k, _| !k.starts_with("GIT_"));
    for key in ["GIT_CONFIG_GLOBAL", "GIT_CONFIG_SYSTEM"] {
        base.insert(key.into(), empty.to_string_lossy().into_owned());
    }
    Git::new(
        GitRuntime::from_root(root).expect("run node scripts/fetch-git.mjs"),
        base.into_iter().collect(),
    )
    .unwrap()
}

/// 뼈대 full 보관함 + 첫 커밋
fn vault(git: &Git) -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let d = fs::canonicalize(tmp.path()).unwrap();
    for (rel, text) in [
        ("VAULT_RULES.md", "# rules\n"),
        ("Clippings/.gitkeep", ""),
        ("raw/.gitkeep", ""),
        ("templates/.gitkeep", ""),
        ("outputs/runs/.gitkeep", ""),
        ("wiki/topics/.gitkeep", ""),
        ("wiki/INDEX.md", "# Index\n\n## Articles\n\n## Topics\n"),
        ("wiki/TOPIC_MAP.md", "# Topic Map\n\n## Root Topics\n"),
    ] {
        let full = d.join(rel);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, text).unwrap();
    }
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec!["config", "user.name", "Test User"],
        vec!["config", "user.email", "t@example.com"],
        vec!["add", "-A"],
        vec!["commit", "-qm", "chore: create vault"],
    ] {
        git.run(&d, &args).unwrap();
    }
    (tmp, d)
}

struct Harness {
    app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    events: Seen,
    _data: tempfile::TempDir,
}

impl Harness {
    /// `claude` = 설정에 적을 CLI 경로(None 이면 PATH·홈을 비워 아무것도 못 찾는다), `pick` = 열 보관함
    fn new(claude: Option<&Path>, pick: Option<PathBuf>) -> Self {
        let data_dir = tempfile::tempdir().unwrap();
        let data = data_dir.path().to_path_buf();
        let settings = match claude {
            Some(path) => json!({ "claudePath": path }),
            None => json!({}),
        };
        fs::write(data.join("settings.json"), settings.to_string()).unwrap();
        let env: Env = [
            ("HOME".to_string(), data.to_string_lossy().into_owned()),
            ("PATH".to_string(), "/usr/bin:/bin".to_string()),
        ]
        .into_iter()
        .collect();
        let events: Seen = Arc::default();
        let sink = Arc::clone(&events);
        let state = AppState::new(
            SettingsStore::new(&data),
            AppInfo::current("0"),
            move |e, p| sink.lock().unwrap().push((e.to_string(), p)),
        )
        .with_base_env(env)
        .with_git(Some(git()))
        .with_folder_picker(move || pick.clone());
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
            _data: data_dir,
        }
    }

    fn call(&self, cmd: &str, args: Value) -> Result<Value, Value> {
        invoke(&self.window, cmd, args)
    }

    fn open(&self) {
        let status = self.call("vault_open", json!({})).unwrap();
        assert_eq!(status["kind"], "full", "{status}");
    }

    fn seen(&self, event: &str) -> Vec<Value> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| e == event)
            .map(|(_, p)| p.clone())
            .collect()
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

/// 팀 저장소(로컬 bare)를 origin 으로 달고, 같은 저장소를 받은 동료가 새 커밋을 올린다 — 그 커밋 sha
/// 네트워크 git(push·fetch·clone)은 spawn 으로만 돈다
fn net(git: &Git, dir: &Path, args: &[&str]) {
    git.spawn(dir, args, &SpawnOpts::default())
        .unwrap_or_else(|err| panic!("git {args:?}: {err:?}"));
}

fn team_with_new_commit(git: &Git, dir: &Path, root: &Path) -> String {
    let bare = root.join("team.git");
    fs::create_dir_all(&bare).unwrap();
    git.run(&bare, &["init", "-q", "--bare", "-b", "main"])
        .unwrap();
    let bare_path = bare.to_string_lossy().into_owned();
    git.run(dir, &["remote", "add", "origin", &bare_path])
        .unwrap();
    net(git, dir, &["push", "-q", "origin", "main:main"]);
    net(git, dir, &["fetch", "-q", "origin"]);
    git.run(
        dir,
        &["branch", "-q", "--set-upstream-to=origin/main", "main"],
    )
    .unwrap();
    net(git, root, &["clone", "-q", &bare_path, "mate"]);
    let mate = root.join("mate");
    fs::write(mate.join("wiki/mate.md"), "# Mate\n\nfrom the team\n").unwrap();
    git.run(&mate, &["add", "-A"]).unwrap();
    git.run(
        &mate,
        &[
            "-c",
            "user.name=m",
            "-c",
            "user.email=m@x",
            "commit",
            "-qm",
            "mate page",
        ],
    )
    .unwrap();
    net(git, &mate, &["push", "-q", "origin", "main"]);
    run_git(git, &mate, &["rev-parse", "HEAD"])
}

fn clipping(dir: &Path) {
    fs::write(
        dir.join("Clippings/back-pressure.md"),
        "---\ntitle: Back Pressure\nsource: https://example.com/bp\n---\n\nqueues push back.\n",
    )
    .unwrap();
}

fn phases(h: &Harness) -> Vec<String> {
    h.seen(events::INGEST_EVENT)
        .into_iter()
        .filter(|e| e["type"] == "phase")
        .map(|e| e["phase"].as_str().unwrap().to_string())
        .collect()
}

fn has_commit(git: &Git, dir: &Path, sha: &str) -> bool {
    git.run(dir, &["cat-file", "-e", &format!("{sha}^{{commit}}")])
        .is_ok()
}

#[test]
fn an_unreachable_team_repo_stops_wikify_before_a_work_branch() {
    let git = git();
    let (_tmp, dir) = vault(&git);
    clipping(&dir);
    let gone = dir.parent().unwrap().join("gone-team.git");
    git.run(&dir, &["remote", "add", "origin", &gone.to_string_lossy()])
        .unwrap();
    let h = Harness::new(Some(&fake_e2e()), Some(dir.clone()));
    h.open();

    let outcome = h.call("ingest_start", json!({})).unwrap();
    assert_eq!(outcome["status"], "sync-needed", "{outcome}");
    assert!(outcome["reason"]["kind"].is_string(), "{outcome}");
    // 작업 브랜치를 만들지 않았다 — 자료도 그대로
    assert_eq!(run_git(&git, &dir, &["branch", "--show-current"]), "main");
    assert_eq!(
        run_git(&git, &dir, &["branch", "--list", "app/ingest-*"]),
        ""
    );
    assert!(dir.join("Clippings/back-pressure.md").is_file());
    assert_eq!(phases(&h), vec!["sync".to_string()]);
    let state = h.app.state::<AppState>();
    assert_eq!(state.activity_holder(&dir), None);
}

#[test]
fn a_new_team_commit_is_received_before_the_work_branch() {
    let git = git();
    let (_tmp, dir) = vault(&git);
    let side = tempfile::tempdir().unwrap();
    let theirs = team_with_new_commit(&git, &dir, side.path());
    clipping(&dir);
    let h = Harness::new(Some(&fake_e2e()), Some(dir.clone()));
    h.open();

    let outcome = h.call("ingest_start", json!({})).unwrap();
    assert_eq!(outcome["status"], "succeeded", "{outcome}");
    let branch = outcome["branch"].as_str().unwrap();
    // 받은 팀 커밋이 기본 줄기에 있고, 작업 브랜치는 그 위에서 갈라졌다
    assert!(
        has_commit(&git, &dir, &theirs),
        "team commit was not received"
    );
    git.run(&dir, &["merge-base", "--is-ancestor", &theirs, "main"])
        .unwrap();
    git.run(&dir, &["merge-base", "--is-ancestor", &theirs, branch])
        .unwrap();
    assert!(dir.join("wiki/mate.md").is_file());
    assert_eq!(phases(&h).first().map(String::as_str), Some("sync"));
}

#[test]
fn skip_sync_wikifies_without_receiving() {
    let git = git();
    let (_tmp, dir) = vault(&git);
    let side = tempfile::tempdir().unwrap();
    let theirs = team_with_new_commit(&git, &dir, side.path());
    clipping(&dir);
    let h = Harness::new(Some(&fake_e2e()), Some(dir.clone()));
    h.open();

    let outcome = h.call("ingest_start", json!({ "skipSync": true })).unwrap();
    assert_eq!(outcome["status"], "succeeded", "{outcome}");
    assert!(
        !has_commit(&git, &dir, &theirs),
        "received despite skipSync"
    );
    assert!(!phases(&h).iter().any(|p| p == "sync"), "{:?}", phases(&h));
}

#[test]
fn a_vault_without_a_team_repo_does_not_try_to_receive() {
    let git = git();
    let (_tmp, dir) = vault(&git);
    clipping(&dir);
    let h = Harness::new(Some(&fake_e2e()), Some(dir.clone()));
    h.open();

    let outcome = h.call("ingest_start", json!({})).unwrap();
    assert_eq!(outcome["status"], "succeeded", "{outcome}");
    assert!(!phases(&h).iter().any(|p| p == "sync"), "{:?}", phases(&h));
}
