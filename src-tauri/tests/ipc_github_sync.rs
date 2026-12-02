//! AC-24 앱 명령 — 가짜 GitHub 로 device flow 로그인·팀 받기·PR 열기를 명령 이름·인자로 불러 본다.
//! 팀 저장소는 `https://github.com/team/vault.git` 를 로컬 bare 로 바꿔 쓰는(`insteadOf`) 보관함이다 — 네트워크 없이 돈다.
//! ui-hangul-ignore: 테스트
#![cfg(unix)]

#[path = "../../crates/doki-github/tests/support/fake_github.rs"]
mod fake_github;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use doki_git::{Git, GitRuntime, SpawnOpts, host_target};
use doki_github::{Endpoints, MemoryStore};
use doki_lib::{AppInfo, AppState, specta_builder};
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
const TOKEN: &str = "gho_app_secret";

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources/git")
        .join(host_target());
    let empty = std::env::temp_dir().join("doki-ipc-github-empty.gitconfig");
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
    _tmp: tempfile::TempDir,
    root: PathBuf,
    fake: FakeGithub,
    plain: Git,
    events: Arc<Mutex<Vec<(String, Value)>>>,
}

impl Harness {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let fake = FakeGithub::start(TOKEN);
        let plain = git();
        let vault = root.join("vault");
        fs::create_dir_all(&vault).unwrap();
        let skeleton = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../resources/vault-kit/projects/doki-app/vault-skeleton");
        doki_vault::create_vault(&plain, &vault, &skeleton, None).expect("create vault");
        fs::write(vault.join("wiki/a.md"), "# A\n\nfirst\n").unwrap();
        run(&plain, &vault, &["add", "-A"]);
        run(
            &plain,
            &vault,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@x",
                "commit",
                "-q",
                "-m",
                "a",
            ],
        );
        // 팀 저장소 — github 주소를 로컬 bare 로
        let bare = root.join("team.git");
        fs::create_dir_all(&bare).unwrap();
        run(&plain, &bare, &["init", "-q", "--bare", "-b", "main"]);
        run(&plain, &vault, &["remote", "add", "origin", TEAM]);
        let key = format!("url.{}.insteadOf", bare.to_string_lossy());
        run(&plain, &vault, &["config", &key, TEAM]);
        let bare_path = bare.to_string_lossy().into_owned();
        plain
            .spawn(
                &vault,
                &["push", "-q", &bare_path, "main:main"],
                &SpawnOpts::default(),
            )
            .unwrap();
        run(
            &plain,
            &vault,
            &["update-ref", "refs/remotes/origin/main", "main"],
        );
        plain
            .spawn(
                &root,
                &["clone", "-q", &bare_path, "mate"],
                &SpawnOpts::default(),
            )
            .unwrap();

        let events: Arc<Mutex<Vec<(String, Value)>>> = Arc::default();
        let seen = Arc::clone(&events);
        let picked = vault.clone();
        let state = AppState::new(
            SettingsStore::new(root.join("data")),
            AppInfo::current("0"),
            move |event, payload| seen.lock().unwrap().push((event.to_string(), payload)),
        )
        .with_github(
            Endpoints::new(&fake.base, &fake.base),
            Arc::new(MemoryStore::default()),
        )
        .with_git(Some(git()))
        .with_folder_picker(move || Some(picked.clone()));
        let app = mock_builder()
            .manage(state)
            .invoke_handler(specta_builder::<MockRuntime>().invoke_handler())
            .build(mock_context(noop_assets()))
            .expect("mock app");
        let window = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("main window");
        let h = Self {
            _app: app,
            window,
            _tmp: tmp,
            root,
            fake,
            plain,
            events,
        };
        h.call("vault_open", json!({}));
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
        .unwrap_or_else(|err| panic!("{cmd} rejected: {err:?}"))
    }

    fn vault(&self) -> PathBuf {
        self.root.join("vault")
    }

    fn bare(&self) -> PathBuf {
        self.root.join("team.git")
    }

    fn git(&self, dir: &Path, args: &[&str]) -> String {
        run(&self.plain, dir, args)
    }

    fn sign_in(&self) {
        let start = self.call("github_auth_start", json!({}));
        assert_eq!(start["status"], "started", "{start}");
        assert_eq!(start["userCode"], "WDJB-MJHT");
        let done = self.call("github_auth_finish", json!({}));
        assert_eq!(done, json!({ "status": "signed-in", "login": "mina" }));
    }

    fn mate_pushes(&self, rel: &str, text: &str) {
        let mate = self.root.join("mate");
        fs::write(mate.join(rel), text).unwrap();
        self.git(&mate, &["add", "-A"]);
        self.git(
            &mate,
            &[
                "-c",
                "user.name=m",
                "-c",
                "user.email=m@x",
                "commit",
                "-q",
                "-m",
                rel,
            ],
        );
        self.plain
            .spawn(
                &mate,
                &["push", "-q", "origin", "main"],
                &SpawnOpts::default(),
            )
            .unwrap();
    }

    fn commit_edit(&self, rel: &str, text: &str) {
        let vault = self.vault();
        fs::write(vault.join(rel), text).unwrap();
        self.git(&vault, &["add", "-A"]);
        let message = format!("edit: {rel}");
        self.git(
            &vault,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@x",
                "commit",
                "-q",
                "-m",
                &message,
            ],
        );
    }

    fn sync_events(&self) -> usize {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| e == "vault:sync-changed")
            .count()
    }
}

fn run(git: &Git, dir: &Path, args: &[&str]) -> String {
    git.run(dir, args).unwrap()
}

#[test]
fn sign_in_receive_and_send_edits_through_the_app() {
    let h = Harness::new();
    assert_eq!(
        h.call("github_auth_state", json!({})),
        json!({ "loggedIn": false, "login": null })
    );
    // 로그인 전 받기 — 다시 로그인하라고만 한다
    let before = h.call("sync_vault", json!({}));
    assert_eq!(before["skipped"], "signed-out", "{before}");

    h.sign_in();
    assert_eq!(
        h.call("github_auth_state", json!({})),
        json!({ "loggedIn": true, "login": "mina" })
    );
    let user = h.fake.seen("GET", "/user");
    assert_eq!(
        user[0].auth.as_deref(),
        Some(format!("Bearer {TOKEN}").as_str())
    );

    // 동료가 올린 것을 받는다 — 저장 안 한 내 편집은 먼저 내 이름의 save: 로
    h.mate_pushes("wiki/b.md", "# B\n");
    fs::write(h.vault().join("wiki/a.md"), "# A\n\nmy unsaved edit\n").unwrap();
    let synced = h.call("sync_vault", json!({}));
    assert_eq!(
        (synced["received"].as_u64(), &synced["error"]),
        (Some(1), &Value::Null),
        "{synced}"
    );
    assert!(h.vault().join("wiki/b.md").exists());
    assert_eq!(
        fs::read_to_string(h.vault().join("wiki/a.md")).unwrap(),
        "# A\n\nmy unsaved edit\n"
    );
    let save = h.git(
        &h.vault(),
        &["log", "--grep", "^save: ", "-n", "1", "--format=%an <%ae>"],
    );
    assert_eq!(save.trim(), "mina <4242+mina@users.noreply.github.com>");
    assert!(h.sync_events() >= 2, "running + result");

    // 안 올린 수정 → 작업 이름 하나 + PR 하나
    h.commit_edit("wiki/a.md", "# A\n\nshared edit\n");
    let sent = h.call("share_edits", json!({ "include": [] }));
    assert_eq!(
        sent,
        json!({ "status": "sent", "url": "https://github.com/team/vault/pull/1", "added": false })
    );
    let pulls = h.fake.seen("POST", "/repos/team/vault/pulls");
    assert_eq!(pulls.len(), 1);
    assert_eq!(
        pulls[0].auth.as_deref(),
        Some(format!("Bearer {TOKEN}").as_str())
    );
    let head = serde_json::from_str::<Value>(&pulls[0].body).unwrap()["head"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        h.git(&h.bare(), &["rev-parse", &format!("refs/heads/{head}")]),
        h.git(&h.vault(), &["rev-parse", "main"])
    );
    let state = h.call("get_sync_state", json!({}));
    assert_eq!(
        state["shared"]["url"], "https://github.com/team/vault/pull/1",
        "{state}"
    );

    // 로그아웃하면 github 로 가는 git 은 다시 막힌다
    h.call("github_sign_out", json!({}));
    assert_eq!(h.call("github_auth_state", json!({}))["loggedIn"], false);
    assert_eq!(h.call("sync_vault", json!({}))["skipped"], "signed-out");
}

#[test]
fn a_public_repo_gets_nothing_pushed() {
    let h = Harness::new();
    // 로그인 전 연결은 로그인부터
    assert_eq!(
        h.call(
            "connect_remote",
            json!({ "url": "https://github.com/team/other" })
        ),
        json!({ "status": "failed", "reason": { "kind": "login" } })
    );
    h.sign_in();
    h.fake.set_public("team/vault", true);
    h.commit_edit("wiki/a.md", "# A\n\nprivate notes\n");
    let main_before = h.git(&h.bare(), &["rev-parse", "main"]).trim().to_string();

    assert_eq!(
        h.call("push_remote", json!({})),
        json!({ "status": "failed", "reason": { "kind": "public-repo" } })
    );
    let shared = h.call("share_edits", json!({ "include": [] }));
    assert_eq!(
        shared["reason"],
        json!({ "kind": "share", "reason": { "kind": "public-repo" } }),
        "{shared}"
    );
    assert_eq!(h.git(&h.bare(), &["rev-parse", "main"]).trim(), main_before);
    let heads = h.git(
        &h.bare(),
        &["for-each-ref", "--format=%(refname)", "refs/heads/"],
    );
    assert_eq!(heads.trim(), "refs/heads/main");
    assert!(h.fake.seen("POST", "/repos/team/vault/pulls").is_empty());
    // 기억해 둔 공개 여부를 화면에 같이 준다
    assert_eq!(
        h.call("get_remote", json!({})),
        json!({ "url": TEAM, "webUrl": "https://github.com/team/vault", "public": true })
    );

    // 다른 공개 저장소로 바꿔 연결하려 해도 연결하지 않는다
    h.fake.set_public("team/open", true);
    assert_eq!(
        h.call("connect_remote", json!({ "url": "github.com/team/open" })),
        json!({ "status": "failed", "reason": { "kind": "public-repo" } })
    );
    assert_eq!(h.call("get_remote", json!({}))["url"], TEAM);
    assert_eq!(
        h.call(
            "connect_remote",
            json!({ "url": "https://gitlab.com/team/open" })
        ),
        json!({ "status": "failed", "reason": { "kind": "not-repo-url" } })
    );

    // 비공개로 바꾸면 올라간다
    h.fake.set_public("team/vault", false);
    h.call("disconnect_remote", json!({}));
    let key = format!("url.{}.insteadOf", h.bare().to_string_lossy());
    h.git(&h.vault(), &["config", &key, TEAM]);
    assert_eq!(
        h.call(
            "connect_remote",
            json!({ "url": "https://github.com/team/vault" })
        ),
        json!({ "status": "failed", "reason": { "kind": "repo-not-empty" } }),
        "a team repo with history is not overwritten"
    );
    h.git(&h.vault(), &["remote", "add", "origin", TEAM]);
    h.git(
        &h.vault(),
        &["update-ref", "refs/remotes/origin/main", &main_before],
    );
    assert_eq!(
        h.call("push_remote", json!({})),
        json!({ "status": "pushed" })
    );
    assert_eq!(
        h.git(&h.bare(), &["rev-parse", "main"]),
        h.git(&h.vault(), &["rev-parse", "main"])
    );
}

#[test]
fn a_pending_draft_is_left_alone_and_conflicts_are_picked_in_the_app() {
    let h = Harness::new();
    h.sign_in();
    let vault = h.vault();
    h.git(&vault, &["switch", "-q", "-c", "app/ingest-2026-12-01"]);
    h.commit_edit("wiki/draft.md", "# Draft\n");
    let tip = h.git(&vault, &["rev-parse", "HEAD"]);
    h.mate_pushes("wiki/c.md", "# C\n");
    let skipped = h.call("sync_vault", json!({}));
    assert_eq!(skipped["skipped"], "review-pending", "{skipped}");
    assert_eq!(h.git(&vault, &["rev-parse", "HEAD"]), tip);
    assert!(!vault.join("wiki/c.md").exists());
    h.git(&vault, &["switch", "-q", "main"]);

    h.mate_pushes("wiki/a.md", "# A\n\nteam line\n");
    h.commit_edit("wiki/a.md", "# A\n\nmy line\n");
    let synced = h.call("sync_vault", json!({}));
    assert_eq!(synced["conflicts"], json!(["wiki/a.md"]), "{synced}");
    assert_eq!(
        h.call("read_conflict", json!({ "path": "wiki/a.md" })),
        json!({ "status": "sides", "sides": { "path": "wiki/a.md", "team": "# A\n\nteam line\n", "mine": "# A\n\nmy line\n" } })
    );
    assert_eq!(
        h.call("read_conflict", json!({ "path": "wiki/b.md" })),
        json!({ "status": "failed", "reason": "pick-unavailable" })
    );
    assert_eq!(
        h.call(
            "resolve_conflict",
            json!({ "path": "wiki/a.md", "pick": "team" })
        ),
        json!({ "status": "done", "remaining": [] })
    );
    assert_eq!(
        fs::read_to_string(vault.join("wiki/a.md")).unwrap(),
        "# A\n\nteam line\n"
    );
    assert_eq!(h.call("get_sync_state", json!({}))["conflicts"], json!([]));
    assert_eq!(h.git(&vault, &["status", "--porcelain"]), "");
}
