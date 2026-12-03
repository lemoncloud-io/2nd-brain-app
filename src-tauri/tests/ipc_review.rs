//! 승인 명령을 이름·인자로 불러 본다 — 가짜 claude(e2e 시나리오)로 위키화한 작업 브랜치에서 한 페이지를 거절하고 확정하면
//! 승인한 페이지만 기본 브랜치에 들어가고, 직후 되돌리면 승인 대기로 돌아가는지(AC-19). 검증이 막은 결함은 검토 항목이
//! 되고 병합하면 지워진다. 다른 일이 보관함을 쥐고 있으면 거절한다. 가짜 CLI 가 sh 스크립트라 unix 에서만 돈다.
//! ui-hangul-ignore: 테스트 주석
#![cfg(unix)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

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
    let empty = std::env::temp_dir().join("doki-ipc-review-empty.gitconfig");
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

/// 뼈대로 만든 보관함 + 대기함 자료 하나
fn vault(git: &Git) -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = fs::canonicalize(tmp.path()).unwrap().join("vault");
    fs::create_dir_all(&dir).unwrap();
    let skeleton = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../resources/vault-kit/projects/doki-app/vault-skeleton");
    doki_vault::create_vault(git, &dir, &skeleton, None).expect("create vault");
    fs::write(
        dir.join("Clippings/back-pressure.md"),
        "---\ntitle: Back Pressure\nsource: https://example.com/bp\n---\n\nqueues push back.\n",
    )
    .unwrap();
    (tmp, dir)
}

struct Harness {
    app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    events: Seen,
    _data: tempfile::TempDir,
}

impl Harness {
    fn new(pick: Option<PathBuf>) -> Self {
        let data_dir = tempfile::tempdir().unwrap();
        let data = data_dir.path().to_path_buf();
        fs::write(
            data.join("settings.json"),
            json!({ "claudePath": fake_e2e() }).to_string(),
        )
        .unwrap();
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

    fn call(&self, cmd: &str, args: Value) -> Value {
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
        .unwrap_or_else(|err| panic!("{cmd} rejected: {err:?}"))
    }

    fn open(&self) {
        let status = self.call("vault_open", json!({}));
        assert_eq!(status["kind"], "full", "{status}");
    }

    /// 가짜 claude 로 위키화 — keep-page·drop-page 두 페이지를 작업 브랜치에 남긴다
    fn wikify(&self) -> String {
        let outcome = self.call("ingest_start", json!({}));
        assert_eq!(outcome["status"], "succeeded", "{outcome}");
        outcome["branch"].as_str().unwrap().to_string()
    }

    fn activity(&self) -> Vec<Value> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| e == events::ACTIVITY_CHANGED)
            .map(|(_, p)| p.clone())
            .collect()
    }
}

fn run_git(git: &Git, dir: &Path, args: &[&str]) -> String {
    git.run(dir, args).unwrap().trim().to_string()
}

#[test]
fn approving_one_page_and_rejecting_another_merges_only_the_kept_page_and_undo_reopens() {
    let git = git();
    let (_tmp, dir) = vault(&git);
    let h = Harness::new(Some(dir.clone()));
    h.open();
    let main_before = run_git(&git, &dir, &["rev-parse", "main"]);
    let branch = h.wikify();

    let listed = h.call("review_list", json!({}));
    assert_eq!(listed["status"], "ready", "{listed}");
    assert_eq!(listed["listing"]["branch"], branch.as_str());
    assert_eq!(listed["listing"]["defaultBranch"], "main");
    assert_eq!(
        listed["listing"]["pages"],
        json!([
            { "path": "wiki/drop-page.md", "slug": "drop-page", "status": "added", "edited": false },
            { "path": "wiki/keep-page.md", "slug": "keep-page", "status": "added", "edited": false }
        ])
    );

    let events_before = h.activity().len();
    let outcome = h.call(
        "review_finalize",
        json!({ "rejected": ["wiki/drop-page.md"] }),
    );
    assert_eq!(
        outcome,
        // 팀 저장소가 없으면 GitHub 쪽 칸은 모두 비어 있다
        json!({
            "status": "merged",
            "branch": branch.as_str(),
            "rejected": ["drop-page"],
            "teamReview": null,
            "shareError": null,
            "published": null,
            "publishError": null
        }),
        "{outcome}"
    );
    // 확정이 보관함을 쥐었다 놓았다
    assert_eq!(h.activity()[events_before..], [json!(true), json!(false)]);
    assert_eq!(run_git(&git, &dir, &["branch", "--show-current"]), "main");
    let tree = run_git(
        &git,
        &dir,
        &["ls-tree", "-r", "--name-only", "main", "--", "wiki"],
    );
    assert!(tree.contains("wiki/keep-page.md"), "{tree}");
    assert!(!tree.contains("wiki/drop-page.md"), "{tree}");
    let index = run_git(&git, &dir, &["show", "main:wiki/INDEX.md"]);
    assert!(index.contains("[[wiki/keep-page"), "{index}");
    assert!(!index.contains("drop-page"), "{index}");
    // 승인 대기가 끝났으니 목록은 빈 상태
    assert_eq!(
        h.call("review_list", json!({})),
        json!({ "status": "failed", "reason": { "kind": "idle" } })
    );

    let undone = h.call("review_undo_merge", json!({ "branch": branch.as_str() }));
    assert_eq!(
        undone,
        json!({ "status": "undone", "branch": branch.as_str() })
    );
    assert_eq!(run_git(&git, &dir, &["rev-parse", "main"]), main_before);
    assert_eq!(
        run_git(&git, &dir, &["branch", "--show-current"]),
        branch.as_str()
    );
    let again = h.call("review_list", json!({}));
    assert_eq!(
        again["listing"]["pages"],
        json!([{ "path": "wiki/keep-page.md", "slug": "keep-page", "status": "added", "edited": false }])
    );
    // 다시 확정하면 병합 하나만 남는다
    assert_eq!(
        h.call("review_finalize", json!({ "rejected": [] }))["status"],
        "merged"
    );
    assert_eq!(
        run_git(&git, &dir, &["rev-list", "--merges", "--count", "main"]),
        "1"
    );
}

#[test]
fn verify_defects_become_review_items_until_a_merge_clears_them() {
    let git = git();
    let (_tmp, dir) = vault(&git);
    let h = Harness::new(Some(dir.clone()));
    h.open();
    h.wikify();
    // 실행 기록을 지운 위키화 — 병합 전 검증이 막는다
    let run_log = run_git(
        &git,
        &dir,
        &["diff", "--name-only", "main...HEAD", "--", "outputs/runs"],
    );
    assert!(!run_log.is_empty());
    run_git(&git, &dir, &["rm", "-q", "--", &run_log]);
    run_git(
        &git,
        &dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "drop run log",
        ],
    );
    let head = run_git(&git, &dir, &["rev-parse", "HEAD"]);
    let main = run_git(&git, &dir, &["rev-parse", "main"]);

    let outcome = h.call("review_finalize", json!({ "rejected": [] }));
    assert_eq!(outcome["status"], "verify-failed", "{outcome}");
    assert_eq!(run_git(&git, &dir, &["rev-parse", "main"]), main);
    let items = h.call("review_items_list", json!({}));
    let items = items.as_array().unwrap();
    assert!(!items.is_empty());
    assert!(items.iter().all(|i| i["source"] == "verify"), "{items:?}");
    let id = items[0]["id"].as_str().unwrap();

    assert_eq!(
        h.call("review_items_dismiss", json!({ "id": id })),
        json!(true)
    );
    assert_eq!(
        h.call("review_items_dismiss", json!({ "id": id })),
        json!(false)
    );
    assert_eq!(
        h.call("review_items_list_dismissed", json!({}))[0]["id"],
        id
    );
    assert_eq!(
        h.call("review_items_restore", json!({ "id": id })),
        json!(true)
    );
    assert_eq!(
        h.call("review_items_list", json!({}))
            .as_array()
            .unwrap()
            .len(),
        items.len()
    );

    // 실행 기록을 되살리면 병합되고 지난 결함은 지워진다
    run_git(
        &git,
        &dir,
        &["checkout", &format!("{head}~1"), "--", &run_log],
    );
    run_git(
        &git,
        &dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "restore run log",
        ],
    );
    assert_eq!(
        h.call("review_finalize", json!({ "rejected": [] }))["status"],
        "merged"
    );
    assert_eq!(h.call("review_items_list", json!({})), json!([]));
}

#[test]
fn review_says_why_without_a_vault_a_full_vault_or_a_free_vault() {
    let none = Harness::new(None);
    let no_vault = json!({ "status": "failed", "reason": { "kind": "no-vault" } });
    assert_eq!(none.call("review_list", json!({})), no_vault);
    assert_eq!(
        none.call("review_finalize", json!({ "rejected": [] })),
        no_vault
    );
    assert_eq!(
        none.call(
            "review_undo_merge",
            json!({ "branch": "app/ingest-2026-11-30" })
        ),
        no_vault
    );
    assert_eq!(none.call("review_items_list", json!({})), json!([]));
    assert_eq!(
        none.call("review_items_dismiss", json!({ "id": "x" })),
        json!(false)
    );

    let plain = tempfile::tempdir().unwrap();
    fs::write(plain.path().join("note.md"), "# note\n").unwrap();
    let generic = Harness::new(Some(plain.path().to_path_buf()));
    generic.call("vault_open", json!({}));
    assert_eq!(
        generic.call("review_list", json!({})),
        json!({ "status": "failed", "reason": { "kind": "read-only-folder" } })
    );

    // 위키화가 보관함을 쥐고 있으면 확정·되돌리기는 기다리지 않고 거절한다
    let git = git();
    let (_tmp, dir) = vault(&git);
    let h = Harness::new(Some(dir.clone()));
    h.open();
    let branch = h.wikify();
    let head = run_git(&git, &dir, &["rev-parse", "HEAD"]);
    let state = h.app.state::<AppState>();
    let held = state.begin_activity(&dir, EditLock::Ingest).unwrap();
    let busy = json!({ "status": "failed", "reason": { "kind": "busy", "holder": "ingest" } });
    assert_eq!(h.call("review_finalize", json!({ "rejected": [] })), busy);
    assert_eq!(
        h.call("review_undo_merge", json!({ "branch": branch.as_str() })),
        busy
    );
    assert_eq!(run_git(&git, &dir, &["rev-parse", "HEAD"]), head);
    drop(held);
    assert_eq!(
        h.call("review_finalize", json!({ "rejected": [] }))["status"],
        "merged"
    );
}
