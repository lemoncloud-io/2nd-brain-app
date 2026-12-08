//! 위키화 명령을 이름·인자로 불러 본다 — 가짜 claude(e2e 시나리오)가 초안을 `@@` 블록으로 답하면 앱이 작업 브랜치에
//! 커밋하고 진행을 `ingest:event` 로 흘리는지, 도는 동안 편집 저장·두 번째 위키화를 거절하는지, 취소가 자료를 대기함으로
//! 돌려놓는지(AC-18). 가짜 CLI 가 sh 스크립트라 unix 에서만 돈다. ui-hangul-ignore: 테스트 주석
#![cfg(unix)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use doki_cli::resolve::Env;
use doki_git::{Git, GitRuntime, host_target};
use doki_ingest::EditLock;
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
    let empty = std::env::temp_dir().join("doki-ipc-wikify-empty.gitconfig");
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
    data: PathBuf,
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
            data,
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

#[test]
fn a_wikify_run_commits_drafts_on_a_work_branch_and_streams_progress() {
    let git = git();
    let (_tmp, dir) = vault(&git);
    fs::write(
        dir.join("Clippings/back-pressure.md"),
        "---\ntitle: Back Pressure\nsource: https://example.com/bp\n---\n\nqueues push back.\n",
    )
    .unwrap();
    let h = Harness::new(Some(&fake_e2e()), Some(dir.clone()));
    h.open();

    let outcome = h.call("ingest_start", json!({})).unwrap();
    assert_eq!(outcome["status"], "succeeded", "{outcome}");
    let branch = outcome["branch"].as_str().unwrap();
    assert!(branch.starts_with("app/ingest-"), "{branch}");
    assert_eq!(run_git(&git, &dir, &["branch", "--show-current"]), branch);
    // 기본 브랜치는 그대로 — 작업은 작업 브랜치 커밋에만 있다
    assert_eq!(
        run_git(&git, &dir, &["log", "--format=%s", "main"]),
        "chore: create vault"
    );
    let subjects = run_git(&git, &dir, &["log", "--format=%s", "main..HEAD"]);
    assert!(
        subjects.starts_with("feat: ingest 1 clippings into wiki"),
        "{subjects}"
    );
    assert!(dir.join("wiki/keep-page.md").is_file());
    assert!(dir.join("raw/back-pressure.md").is_file());
    assert!(!dir.join("Clippings/back-pressure.md").exists());

    // 진행 — 엔진 확인 → AI 작업 → 초안(진행 수) → 정리
    let phases: Vec<Value> = h
        .seen(events::INGEST_EVENT)
        .into_iter()
        .filter(|e| e["type"] == "phase")
        .collect();
    let names: Vec<&str> = phases
        .iter()
        .map(|e| e["phase"].as_str().unwrap())
        .collect();
    assert_eq!(names.first(), Some(&"engine"), "{phases:?}");
    assert!(
        names.contains(&"write") && names.contains(&"draft"),
        "{phases:?}"
    );
    assert_eq!(names.last(), Some(&"assemble"), "{phases:?}");
    let last_draft = phases.iter().rev().find(|e| e["phase"] == "draft").unwrap();
    assert_eq!(last_draft["progress"]["done"], 1, "{last_draft}");
    assert_eq!(last_draft["progress"]["total"], 1, "{last_draft}");
    // 자료 형편은 kebab 종류로 실린다 — 화면 이름은 렌더러 사전이 만든다
    assert_eq!(
        last_draft["progress"]["sources"][0]["state"], "done",
        "{last_draft}"
    );
    // 진행 표시는 켜졌다 꺼진다
    assert_eq!(
        h.seen(events::ACTIVITY_CHANGED),
        vec![json!(true), json!(false)]
    );

    // 마지막 실행 기록
    let queue = h.call("ingest_queue", json!({})).unwrap();
    assert_eq!(queue[0]["clippingName"], "back-pressure.md", "{queue}");
    assert_eq!(queue[0]["status"], "done", "{queue}");
    assert!(h.data.join("ingest-queue").is_dir());
}

#[test]
fn while_wikify_holds_the_vault_edits_and_a_second_run_are_refused() {
    let git = git();
    let (_tmp, dir) = vault(&git);
    let h = Harness::new(Some(&fake_e2e()), Some(dir.clone()));
    h.open();
    let doc = h
        .call("wiki_read_page", json!({ "rel": "wiki/INDEX.md" }))
        .unwrap();
    let state = h.app.state::<AppState>();
    let held = state.begin_activity(&dir, EditLock::Ingest).unwrap();

    let saved = h
        .call(
            "wiki_write_page",
            json!({ "rel": "wiki/INDEX.md", "text": "# changed\n", "baseHash": doc["hash"] }),
        )
        .unwrap_err();
    assert_eq!(saved, json!({ "code": "edit-locked", "detail": "ingest" }));
    let second = h.call("ingest_start", json!({})).unwrap();
    assert_eq!(
        second,
        json!({ "status": "failed", "reason": { "kind": "busy", "holder": "ingest" } })
    );

    // 도는 동안 바뀐 파일은 알리지 않고 쌓아 둔다 — 놓으면 그때 알린다
    fs::write(dir.join("wiki/held.md"), "# held\n").unwrap();
    std::thread::sleep(Duration::from_millis(1200));
    let announced = |h: &Harness| {
        h.seen(events::WIKI_CHANGED).iter().any(|rels| {
            rels.as_array()
                .is_some_and(|r| r.iter().any(|x| x == "wiki/held.md"))
        })
    };
    assert!(!announced(&h), "held change was announced");

    drop(held);
    assert_eq!(state.activity_holder(&dir), None);
    let waited = Instant::now();
    while !announced(&h) {
        assert!(
            waited.elapsed() < Duration::from_secs(5),
            "released change never announced"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    // 놓은 뒤엔 저장이 된다
    h.call(
        "wiki_write_page",
        json!({ "rel": "wiki/INDEX.md", "text": "# changed\n", "baseHash": doc["hash"] }),
    )
    .unwrap();
}

#[test]
fn wikify_says_why_without_a_vault_a_full_vault_or_an_engine() {
    let none = Harness::new(Some(&fake_e2e()), None);
    assert_eq!(
        none.call("ingest_start", json!({})).unwrap(),
        json!({ "status": "failed", "reason": { "kind": "no-vault" } })
    );
    assert_eq!(none.call("ingest_queue", json!({})).unwrap(), json!([]));
    none.call("ingest_cancel", json!({})).unwrap();

    // 뼈대 없는 아무 폴더는 읽기만 한다
    let plain = tempfile::tempdir().unwrap();
    fs::write(plain.path().join("note.md"), "# note\n").unwrap();
    let generic = Harness::new(Some(&fake_e2e()), Some(plain.path().to_path_buf()));
    generic.call("vault_open", json!({})).unwrap();
    assert_eq!(
        generic.call("ingest_start", json!({})).unwrap(),
        json!({ "status": "failed", "reason": { "kind": "read-only-folder" } })
    );

    // AI 프로그램이 없다 — 명령 오류 code 를 그대로 싣고, 자료는 손대지 않는다
    let git = git();
    let (_tmp, dir) = vault(&git);
    fs::write(dir.join("Clippings/a.md"), "# a\n\nbody\n").unwrap();
    let h = Harness::new(None, Some(dir.clone()));
    h.open();
    let outcome = h.call("ingest_start", json!({})).unwrap();
    assert_eq!(outcome["status"], "failed", "{outcome}");
    assert_eq!(outcome["reason"]["kind"], "cli", "{outcome}");
    assert_eq!(outcome["reason"]["code"], "cli-not-installed", "{outcome}");
    assert!(dir.join("Clippings/a.md").is_file());
    assert_eq!(run_git(&git, &dir, &["branch", "--show-current"]), "main");
    // 끝나면 잠금을 놓는다
    assert_eq!(
        h.seen(events::ACTIVITY_CHANGED),
        vec![json!(true), json!(false)]
    );
}

/// 로그인 상태는 e2e 가짜가, 초안은 오래 걸리는 가짜 — 취소가 들어올 틈
fn slow_drafter(dir: &Path) -> PathBuf {
    let script = dir.join("claude");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\ncase \"$1\" in --version|auth) exec '{}' \"$@\" ;; esac\ncat > /dev/null\necho '{{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"s\"}}'\nsleep 30 &\nwait\n",
            fake_e2e().display()
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    script
}

#[test]
fn canceling_a_run_puts_the_clippings_back_in_the_queue() {
    let git = git();
    let (_tmp, dir) = vault(&git);
    fs::write(dir.join("Clippings/a.md"), "# a\n\nbody\n").unwrap();
    let bin = tempfile::tempdir().unwrap();
    let h = Harness::new(Some(&slow_drafter(bin.path())), Some(dir.clone()));
    h.open();

    let started = Instant::now();
    let outcome = std::thread::scope(|s| {
        let window = h.window.clone();
        let run = s.spawn(move || invoke(&window, "ingest_start", json!({})).unwrap());
        // 초안 단계에 들어서면 끊는다
        while !h
            .seen(events::INGEST_EVENT)
            .iter()
            .any(|e| e["type"] == "session")
        {
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "draft never started"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        h.call("ingest_cancel", json!({})).unwrap();
        run.join().unwrap()
    });
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "cancel did not stop the draft"
    );
    assert_eq!(
        outcome,
        json!({ "status": "canceled", "rewound": true }),
        "{outcome}"
    );
    assert!(dir.join("Clippings/a.md").is_file());
    assert_eq!(run_git(&git, &dir, &["branch", "--show-current"]), "main");
    let queue = h.call("ingest_queue", json!({})).unwrap();
    assert_eq!(queue[0]["status"], "canceled", "{queue}");

    // 지난 취소는 다음 실행에 남지 않는다
    fs::write(
        h.data.join("settings.json"),
        json!({ "claudePath": fake_e2e() }).to_string(),
    )
    .unwrap();
    let again = h.call("ingest_start", json!({})).unwrap();
    assert_eq!(again["status"], "succeeded", "{again}");
}
