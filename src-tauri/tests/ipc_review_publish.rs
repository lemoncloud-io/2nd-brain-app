//! AC-6·AC-7·AC-8 앱 명령 — 위키화한 작업 브랜치를 승인하면 혼자 쓰는 내 저장소는 기본 줄기를 올리고, 팀 저장소는 확인 요청(PR)을
//! 열어 기억한다. 팀 확인 중인 승인을 되돌리면 PR 을 먼저 닫고(못 닫으면 되돌리지 않는다) 원격 작업 브랜치를 지운다.
//! 팀 저장소는 `https://github.com/mina/vault.git` 를 로컬 bare 로 바꿔 쓰는(`insteadOf`) 보관함, GitHub 은 가짜다.
//! 가짜 CLI 가 sh 스크립트라 unix 에서만 돈다. ui-hangul-ignore: 테스트 주석
#![cfg(unix)]

#[path = "../../crates/doki-github/tests/support/fake_github.rs"]
mod fake_github;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use doki_cli::resolve::Env;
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

type Seen = Arc<Mutex<Vec<(String, Value)>>>;

const MINE: &str = "https://github.com/mina/vault.git";
const TOKEN: &str = "gho_app_secret";

fn fake_e2e() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test/fixtures/fake-claude/e2e/claude")
}

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources/git")
        .join(host_target());
    let empty = std::env::temp_dir().join("doki-ipc-review-publish-empty.gitconfig");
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

/// 팀 저장소(github 주소 → 로컬 bare)를 단다 — bare 경로
fn link(git: &Git, dir: &Path) -> PathBuf {
    let bare = dir.parent().unwrap().join("team.git");
    fs::create_dir_all(&bare).unwrap();
    git.run(&bare, &["init", "-q", "--bare", "-b", "main"])
        .unwrap();
    git.run(dir, &["remote", "add", "origin", MINE]).unwrap();
    let key = format!("url.{}.insteadOf", bare.to_string_lossy());
    git.run(dir, &["config", &key, MINE]).unwrap();
    let bare_path = bare.to_string_lossy().into_owned();
    git.spawn(
        dir,
        &["push", "-q", &bare_path, "main:main"],
        &SpawnOpts::default(),
    )
    .unwrap();
    git.run(dir, &["update-ref", "refs/remotes/origin/main", "main"])
        .unwrap();
    bare
}

struct Harness {
    _app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    _events: Seen,
    _data: tempfile::TempDir,
    fake: FakeGithub,
}

impl Harness {
    fn new(pick: Option<PathBuf>) -> Self {
        let fake = FakeGithub::start(TOKEN);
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
        .with_github(
            Endpoints::new(&fake.base, &fake.base),
            Arc::new(MemoryStore::default()),
        )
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
            _app: app,
            window,
            _events: events,
            _data: data_dir,
            fake,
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

    fn sign_in(&self) {
        let start = self.call("github_auth_start", json!({}));
        assert_eq!(start["status"], "started", "{start}");
        let done = self.call("github_auth_finish", json!({}));
        assert_eq!(done, json!({ "status": "signed-in", "login": "mina" }));
    }

    /// 구성원 — 나 하나면 혼자 쓰는 저장소
    fn members(&self, logins: &[&str]) {
        let users: Vec<Value> = logins.iter().map(|l| json!({ "login": l })).collect();
        self.fake.reply(
            "GET",
            "/repos/mina/vault/collaborators?per_page=2",
            200,
            Value::Array(users),
        );
    }
}

fn run_git(git: &Git, dir: &Path, args: &[&str]) -> String {
    git.run(dir, args).unwrap().trim().to_string()
}

fn has_branch(git: &Git, dir: &Path, branch: &str) -> bool {
    git.run(
        dir,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ],
    )
    .is_ok()
}

fn reviews_file(vault: &Path) -> Value {
    fs::read(vault.join(".git/2nd-brain-team-reviews.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null)
}

fn setup(members: &[&str]) -> (tempfile::TempDir, PathBuf, PathBuf, Harness, Git) {
    let git = git();
    let (tmp, dir) = vault(&git);
    let bare = link(&git, &dir);
    let h = Harness::new(Some(dir.clone()));
    h.open();
    h.sign_in();
    h.members(members);
    (tmp, dir, bare, h, git)
}

#[test]
fn approving_on_my_own_repo_pushes_the_default_branch() {
    let (_tmp, dir, bare, h, git) = setup(&["mina"]);
    let branch = h.wikify();
    // 위키화 뒤 팀 쪽에 새 커밋 — 확정 잠금 안에서 받으면 바쁨으로 건너뛰어 올리기가 거절된다
    let mate = dir.parent().unwrap().join("mate");
    let bare_path = bare.to_string_lossy().into_owned();
    let mate_path = mate.to_string_lossy().into_owned();
    git.spawn(
        dir.parent().unwrap(),
        &["clone", "-q", &bare_path, &mate_path],
        &SpawnOpts::default(),
    )
    .unwrap();
    fs::write(mate.join("wiki/mate.md"), "# Mate\n").unwrap();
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
            "mate",
        ],
    )
    .unwrap();
    git.spawn(
        &mate,
        &["push", "-q", "origin", "main"],
        &SpawnOpts::default(),
    )
    .unwrap();

    let outcome = h.call("review_finalize", json!({ "rejected": [] }));
    assert_eq!(outcome["status"], "merged", "{outcome}");
    assert_eq!(
        outcome["published"], "https://github.com/mina/vault",
        "{outcome}"
    );
    assert!(
        dir.join("wiki/mate.md").is_file(),
        "team commit not received"
    );
    assert_eq!(outcome["publishError"], Value::Null, "{outcome}");
    assert_eq!(outcome["teamReview"], Value::Null, "{outcome}");
    assert_eq!(
        run_git(&git, &bare, &["rev-parse", "main"]),
        run_git(&git, &dir, &["rev-parse", "main"])
    );
    assert!(!has_branch(&git, &bare, &branch));
}

#[test]
fn approving_on_a_team_repo_opens_a_pull_request_and_undo_closes_it() {
    let (_tmp, dir, bare, h, git) = setup(&["mina", "jun"]);
    let main_before = run_git(&git, &bare, &["rev-parse", "main"]);
    let branch = h.wikify();

    let outcome = h.call("review_finalize", json!({ "rejected": [] }));
    assert_eq!(outcome["status"], "merged", "{outcome}");
    assert_eq!(
        outcome["teamReview"],
        json!({ "number": 1, "url": "https://github.com/mina/vault/pull/1" }),
        "{outcome}"
    );
    assert_eq!(outcome["shareError"], Value::Null, "{outcome}");
    assert_eq!(outcome["published"], Value::Null, "{outcome}");
    // 작업 브랜치만 올라갔다 — 기본 줄기는 사람이 웹에서 합친다
    assert!(has_branch(&git, &bare, &branch));
    assert_eq!(run_git(&git, &bare, &["rev-parse", "main"]), main_before);
    assert!(reviews_file(&dir).get(&branch).is_some());

    let undone = h.call("review_undo_merge", json!({ "branch": branch.as_str() }));
    assert_eq!(
        undone,
        json!({ "status": "undone", "branch": branch.as_str() })
    );
    assert!(h.fake.state.lock().unwrap().closed.contains(&1));
    assert!(!has_branch(&git, &bare, &branch), "remote work branch left");
    assert_eq!(reviews_file(&dir), json!({}));
}

#[test]
fn undo_keeps_the_merge_when_the_pull_request_cannot_be_closed() {
    let (_tmp, dir, bare, h, git) = setup(&["mina", "jun"]);
    let branch = h.wikify();
    let outcome = h.call("review_finalize", json!({ "rejected": [] }));
    assert_eq!(outcome["teamReview"]["number"], 1, "{outcome}");
    let merged = run_git(&git, &dir, &["rev-parse", "main"]);
    h.fake.reply(
        "PATCH",
        "/repos/mina/vault/pulls/1",
        403,
        json!({ "message": "Forbidden" }),
    );

    let undone = h.call("review_undo_merge", json!({ "branch": branch.as_str() }));
    assert_eq!(undone["status"], "close-failed", "{undone}");
    assert_eq!(undone["reason"]["kind"], "no-push-right", "{undone}");
    // 로컬도 팀도 그대로 — 둘이 어긋나지 않는다
    assert_eq!(run_git(&git, &dir, &["rev-parse", "main"]), merged);
    assert!(has_branch(&git, &bare, &branch));
    assert!(reviews_file(&dir).get(&branch).is_some());
}

#[test]
fn a_public_team_repo_gets_nothing_but_the_approval_stands() {
    let (_tmp, dir, bare, h, git) = setup(&["mina", "jun"]);
    h.fake.set_public("mina/vault", true);
    let branch = h.wikify();

    let outcome = h.call("review_finalize", json!({ "rejected": [] }));
    assert_eq!(outcome["status"], "merged", "{outcome}");
    assert_eq!(
        outcome["shareError"],
        json!({ "kind": "public-repo" }),
        "{outcome}"
    );
    assert!(!has_branch(&git, &bare, &branch));
    assert!(
        run_git(&git, &dir, &["log", "--merges", "--format=%s", "main"]).contains(&branch),
        "approval was undone"
    );
}
#[test]
fn undo_that_cannot_go_back_locally_leaves_the_pull_request_open() {
    let (_tmp, dir, bare, h, git) = setup(&["mina", "jun"]);
    let branch = h.wikify();
    let outcome = h.call("review_finalize", json!({ "rejected": [] }));
    assert_eq!(outcome["teamReview"]["number"], 1, "{outcome}");
    // 병합 뒤 기본 줄기에 편집이 쌓였다 — 로컬 되돌리기가 거절된다
    fs::write(dir.join("wiki/after.md"), "# After\n").unwrap();
    git.run(&dir, &["add", "-A"]).unwrap();
    git.run(
        &dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@x",
            "commit",
            "-qm",
            "edit: after",
        ],
    )
    .unwrap();

    let undone = h.call("review_undo_merge", json!({ "branch": branch.as_str() }));
    assert_eq!(
        undone,
        json!({ "status": "failed", "reason": { "kind": "undo-moved" } })
    );
    // 팀 확인 요청은 열린 채, 기억도 원격 작업 브랜치도 그대로
    assert!(h.fake.seen("PATCH", "/repos/mina/vault/pulls/1").is_empty());
    assert!(reviews_file(&dir).get(&branch).is_some());
    assert!(has_branch(&git, &bare, &branch));
}
