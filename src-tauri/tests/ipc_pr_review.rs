//! PR 리뷰 보기 명령(AC-28) — 팀 저장소에 이어진 보관함에서 가짜 GitHub 의 확인 요청을 앱 로그인 토큰으로 읽는다.
//! 로그인 전이면 요청 없이 바로 need-login, 이어지지 않은 보관함은 not-linked, PR 파일 경로로 보관함 파일을 읽지 않는다.
//! ui-hangul-ignore: 테스트
#![cfg(unix)]

#[path = "../../crates/doki-github/tests/support/fake_github.rs"]
mod fake_github;

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use doki_git::{Git, GitRuntime, host_target};
use doki_github::{Endpoints, MemoryStore, TokenStore};
use doki_lib::{AppInfo, AppState, app_invoke_handler};
use doki_settings::SettingsStore;
use fake_github::FakeGithub;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, WebviewWindow, WebviewWindowBuilder};

const TEAM: &str = "https://github.com/team/vault.git";
const TOKEN: &str = "gho_review_app_token";

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources/git")
        .join(host_target());
    let empty = std::env::temp_dir().join("doki-ipc-pr-review-empty.gitconfig");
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

struct Harness {
    _app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    fake: FakeGithub,
    _tmp: tempfile::TempDir,
}

impl Harness {
    /// linked: 보관함에 팀 저장소 주소를 둔다 · token: 앱이 로그인돼 있다 · vault: 보관함을 연다
    fn new(linked: bool, token: bool, vault_open: bool) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let vault = root.join("vault");
        fs::create_dir_all(vault.join("wiki")).unwrap();
        fs::write(vault.join("wiki/secret.md"), "VAULT-SECRET-BODY\n").unwrap();
        let g = git();
        g.run(&vault, &["init", "-q", "-b", "main"]).unwrap();
        if linked {
            g.run(&vault, &["remote", "add", "origin", TEAM]).unwrap();
        }
        let fake = FakeGithub::start(TOKEN);
        fake.add_review(
            json!({
                "number": 7, "title": "Meeting notes", "user": {"login": "mina"},
                "head": {"ref": "app/edits-1"}, "base": {"ref": "main"},
                "html_url": "https://github.com/team/vault/pull/7",
                "updated_at": "2026-11-30T10:00:00Z", "draft": false, "changed_files": 2
            }),
            vec![
                json!({"filename": "wiki/meeting.md", "status": "modified", "additions": 1, "deletions": 1,
                       "patch": "@@ -1 +1 @@\n-old\n+new"}),
                json!({"filename": "../vault/wiki/secret.md", "status": "added", "additions": 1, "deletions": 0,
                       "patch": "@@ -0,0 +1 @@\n+from the pull request"}),
            ],
        );
        let store = Arc::new(MemoryStore::default());
        if token {
            store.write(Some(TOKEN)).unwrap();
        }
        let picked = vault_open.then(|| vault.clone());
        let state = AppState::new(
            SettingsStore::new(root.join("data")),
            AppInfo::current("0"),
            |_, _| {},
        )
        .with_github(Endpoints::new(&fake.base, &fake.base), store)
        .with_git(Some(git()))
        .with_folder_picker(move || picked.clone());
        let app = mock_builder()
            .manage(state)
            .invoke_handler(app_invoke_handler::<MockRuntime>())
            .build(mock_context(noop_assets()))
            .expect("mock app");
        let window = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("main window");
        let h = Self {
            _app: app,
            window,
            fake,
            _tmp: tmp,
        };
        if vault_open {
            h.call("vault_open", json!({}));
        }
        h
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
        .unwrap_or_else(|err| panic!("{cmd} failed: {err:?}"))
    }
}

fn seen_count(fake: &FakeGithub) -> usize {
    fake.state.lock().unwrap().seen.len()
}

#[test]
fn a_linked_signed_in_vault_reads_pulls_and_changed_lines_with_the_app_token() {
    let h = Harness::new(true, true, true);
    let list = h.call("pr_review_list", json!({}));
    assert_eq!(list["kind"], "ready");
    assert_eq!(list["repo"], "team/vault");
    assert_eq!(list["pulls"][0]["number"], 7);
    assert_eq!(list["pulls"][0]["author"], "mina");

    let files = h.call("pr_review_files", json!({"number": 7}));
    assert_eq!(files["kind"], "ready", "{files}");
    let pull = &files["pull"];
    assert_eq!(pull["pull"]["title"], "Meeting notes");
    let lines = &pull["files"][0]["hunks"][0]["lines"];
    assert_eq!(
        lines[0],
        json!({"kind": "del", "old": 1, "new": null, "text": "old"})
    );
    assert_eq!(
        lines[1],
        json!({"kind": "add", "old": null, "new": 1, "text": "new"})
    );
    // PR 파일 경로가 보관함 파일을 가리켜도 글로만 — 보관함 파일 내용은 답에 없다
    assert_eq!(pull["files"][1]["path"], "../vault/wiki/secret.md");
    assert!(!files.to_string().contains("VAULT-SECRET-BODY"));
    for s in h.fake.state.lock().unwrap().seen.iter() {
        assert_eq!(s.auth.as_deref(), Some(format!("Bearer {TOKEN}").as_str()));
    }
}

#[test]
fn before_sign_in_the_answer_is_need_login_at_once_and_nothing_is_sent() {
    let h = Harness::new(true, false, true);
    let at = Instant::now();
    let list = h.call("pr_review_list", json!({}));
    assert_eq!(
        list,
        json!({"kind": "refused", "reason": {"kind": "github", "failure": {"kind": "need-login"}}})
    );
    let files = h.call("pr_review_files", json!({"number": 7}));
    assert_eq!(files["reason"]["failure"]["kind"], "need-login");
    assert!(at.elapsed() < Duration::from_secs(2));
    assert_eq!(seen_count(&h.fake), 0);
    assert_eq!(
        h.call("pr_review_files", json!({"number": 0}))["reason"]["kind"],
        "bad-number"
    );
}

#[test]
fn an_unlinked_vault_or_no_vault_is_refused_without_github() {
    let unlinked = Harness::new(false, true, true);
    assert_eq!(
        unlinked.call("pr_review_list", json!({}))["reason"]["kind"],
        "not-linked"
    );
    assert_eq!(
        unlinked.call("pr_review_files", json!({"number": 7}))["reason"]["kind"],
        "not-linked"
    );
    assert_eq!(seen_count(&unlinked.fake), 0);
    let none = Harness::new(true, true, false);
    assert_eq!(
        none.call("pr_review_list", json!({}))["reason"]["kind"],
        "no-vault"
    );
    assert_eq!(seen_count(&none.fake), 0);
}
