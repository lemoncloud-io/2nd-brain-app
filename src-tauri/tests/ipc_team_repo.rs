//! AC-51 앱 명령 — 가짜 GitHub 로 팀 저장소 만들기·초대·참여·가져오기·조직/팀 보관함 목록을 명령 이름·인자로 불러 본다.
//! 공개 저장소는 만들지 않고(가짜 서버가 받은 본문의 `private: true`), 받은 폴더를 보관함으로 연다.
//! GitHub https 주소는 git 의 `insteadOf` 로 로컬 bare 로 바꿔 쓴다 — 네트워크 없이 돈다. ui-hangul-ignore: 테스트
#![cfg(unix)]

#[path = "../../crates/doki-github/tests/support/fake_github.rs"]
mod fake_github;

use std::collections::{BTreeMap, VecDeque};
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

const TOKEN: &str = "gho_team_repo_app";
const MINE: &str = "https://github.com/alice/2nd-brain.git";
const TEAM: &str = "https://github.com/acme/team.git";

type Picks = Arc<Mutex<VecDeque<Option<PathBuf>>>>;

fn git(config: &Path) -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources/git")
        .join(host_target());
    let mut base: BTreeMap<String, String> = std::env::vars().collect();
    base.retain(|k, _| !k.starts_with("GIT_"));
    for key in ["GIT_CONFIG_GLOBAL", "GIT_CONFIG_SYSTEM"] {
        base.insert(key.into(), config.to_string_lossy().into_owned());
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
    config: PathBuf,
    fake: FakeGithub,
    plain: Git,
    picks: Picks,
    events: Arc<Mutex<Vec<(String, Value)>>>,
}

impl Harness {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let config = root.join("gitconfig");
        fs::write(&config, "").unwrap();
        let fake = FakeGithub::start(TOKEN);
        let plain = git(&config);
        let vault = root.join("vault");
        fs::create_dir_all(&vault).unwrap();
        let skeleton = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../resources/vault-kit/projects/doki-app/vault-skeleton");
        doki_vault::create_vault(&plain, &vault, &skeleton, None).expect("create vault");
        let picks: Picks = Arc::new(Mutex::new(VecDeque::from([Some(vault)])));
        let queue = Arc::clone(&picks);
        let events: Arc<Mutex<Vec<(String, Value)>>> = Arc::default();
        let seen = Arc::clone(&events);
        let state = AppState::new(
            SettingsStore::new(root.join("data")),
            AppInfo::current("0"),
            move |event, payload| seen.lock().unwrap().push((event.to_string(), payload)),
        )
        .with_github(
            Endpoints::new(&fake.base, &fake.base),
            Arc::new(MemoryStore::default()),
        )
        .with_git(Some(git(&config)))
        .with_folder_picker(move || queue.lock().unwrap().pop_front().flatten());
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
            config,
            fake,
            plain,
            picks,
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

    fn sign_in(&self) {
        let start = self.call("github_auth_start", json!({}));
        assert_eq!(start["status"], "started", "{start}");
        let done = self.call("github_auth_finish", json!({}));
        assert_eq!(done["status"], "signed-in", "{done}");
    }

    /// GitHub 주소를 이 bare 로 바꿔 쓴다
    fn rewrite(&self, github_url: &str, bare: &Path) {
        let key = format!("url.{}.insteadOf", bare.to_string_lossy());
        self.plain
            .run(
                &self.root,
                &[
                    "config",
                    "--file",
                    &self.config.to_string_lossy(),
                    &key,
                    github_url,
                ],
            )
            .unwrap();
    }

    fn bare(&self, name: &str) -> PathBuf {
        let bare = self.root.join(name);
        self.plain
            .run(&self.root, &["init", "-q", "--bare", "-b", "main", name])
            .unwrap();
        bare
    }

    /// 팀 저장소 — 이 보관함 뼈대를 올려 둔 bare
    fn team_bare(&self, name: &str) -> PathBuf {
        let bare = self.bare(name);
        let path = bare.to_string_lossy().into_owned();
        self.plain
            .spawn(
                &self.vault(),
                &["push", "-q", &path, "main:main"],
                &SpawnOpts::default(),
            )
            .unwrap();
        bare
    }

    fn pick(&self, dir: Option<PathBuf>) {
        self.picks.lock().unwrap().push_back(dir);
    }

    fn sync_events(&self) -> usize {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| e == "vault:sync-changed")
            .count()
    }

    fn requests(&self) -> usize {
        self.fake.state.lock().unwrap().seen.len()
    }
}

fn private_in(fake: &FakeGithub, path: &str) {
    let posts = fake.seen("POST", path);
    assert_eq!(posts.len(), 1, "{path}");
    let body: Value = serde_json::from_str(&posts[0].body).unwrap();
    // 공개 저장소는 절대 만들지 않는다
    assert_eq!(body["private"], json!(true), "{body}");
}

#[test]
fn a_team_repo_is_created_private_linked_and_pushed() {
    let h = Harness::new();
    // 로그인 전에는 GitHub 로 가지 않는다
    let before = h.call(
        "create_team_repo",
        json!({ "org": null, "name": "2nd-brain" }),
    );
    assert_eq!(
        before,
        json!({ "status": "failed", "failure": { "kind": "github", "failure": { "why": { "kind": "login" } } } })
    );
    assert!(h.fake.seen("POST", "/user/repos").is_empty());

    h.sign_in();
    let bare = h.bare("mine.git");
    h.rewrite(MINE, &bare);
    h.fake
        .reply("POST", "/user/repos", 201, json!({ "clone_url": MINE }));
    let events = h.sync_events();
    let made = h.call(
        "create_team_repo",
        json!({ "org": null, "name": "2nd-brain" }),
    );
    assert_eq!(made, json!({ "status": "created", "url": MINE }), "{made}");
    private_in(&h.fake, "/user/repos");
    assert_eq!(
        h.fake.seen("POST", "/user/repos")[0].auth.as_deref(),
        Some(format!("Bearer {TOKEN}").as_str())
    );
    // 연결되고 첫 올리기까지 됐다
    assert_eq!(h.call("get_remote", json!({}))["url"], MINE);
    let pushed = h
        .plain
        .run(&bare, &["rev-parse", "refs/heads/main"])
        .unwrap();
    let mine = h.plain.run(&h.vault(), &["rev-parse", "main"]).unwrap();
    assert_eq!(pushed, mine);
    assert!(
        h.sync_events() > events,
        "the screen is told the sync state"
    );
}

#[test]
fn an_org_repo_is_private_and_a_taken_name_creates_nothing() {
    let h = Harness::new();
    h.sign_in();
    h.fake.reply(
        "POST",
        "/orgs/acme/repos",
        201,
        json!({ "clone_url": TEAM }),
    );
    h.rewrite(TEAM, &h.bare("team.git"));
    let made = h.call("create_team_repo", json!({ "org": "acme", "name": "team" }));
    assert_eq!(made["status"], "created", "{made}");
    private_in(&h.fake, "/orgs/acme/repos");

    let h = Harness::new();
    h.sign_in();
    h.fake.reply(
        "POST",
        "/user/repos",
        422,
        json!({ "message": "Repository creation failed.", "errors": [{ "message": "name already exists on this account" }] }),
    );
    let taken = h.call(
        "create_team_repo",
        json!({ "org": null, "name": "2nd-brain" }),
    );
    assert_eq!(taken["failure"]["kind"], "github", "{taken}");
    assert_eq!(
        taken["failure"]["failure"]["why"],
        json!({ "kind": "repo-exists" })
    );
    assert!(
        taken["failure"]["failure"]["detail"]
            .as_str()
            .unwrap()
            .contains("already exists")
    );
    assert_eq!(h.call("get_remote", json!({})), Value::Null);
}

#[test]
fn a_created_repo_that_cannot_be_linked_is_told_apart_from_not_created() {
    let h = Harness::new();
    h.sign_in();
    // 이미 내용이 든 저장소 — 연결은 거절되고, 저장소는 GitHub 에 생겼다
    h.rewrite(MINE, &h.team_bare("full.git"));
    h.fake
        .reply("POST", "/user/repos", 201, json!({ "clone_url": MINE }));
    let out = h.call(
        "create_team_repo",
        json!({ "org": null, "name": "2nd-brain" }),
    );
    assert_eq!(
        out,
        json!({
            "status": "failed",
            "failure": {
                "kind": "link",
                "reason": { "kind": "push", "reason": { "kind": "repo-not-empty" } },
                "url": MINE,
                "connected": false
            }
        })
    );
}

#[test]
fn members_are_invited_only_to_the_linked_repo() {
    let h = Harness::new();
    h.sign_in();
    assert_eq!(
        h.call("invite_member", json!({ "username": "bob" })),
        json!({ "status": "failed", "failure": { "kind": "link-first" } })
    );
    h.rewrite(MINE, &h.bare("mine.git"));
    h.fake
        .reply("POST", "/user/repos", 201, json!({ "clone_url": MINE }));
    assert_eq!(
        h.call(
            "create_team_repo",
            json!({ "org": null, "name": "2nd-brain" })
        )["status"],
        "created"
    );
    h.fake
        .reply("GET", "/users/bob", 200, json!({ "login": "bob", "id": 9 }));
    h.fake.reply(
        "PUT",
        "/repos/alice/2nd-brain/collaborators/bob",
        201,
        json!({ "id": 1 }),
    );
    assert_eq!(
        h.call("invite_member", json!({ "username": "bob" })),
        json!({ "status": "invited" })
    );
    let put = h
        .fake
        .seen("PUT", "/repos/alice/2nd-brain/collaborators/bob");
    assert_eq!(
        serde_json::from_str::<Value>(&put[0].body).unwrap(),
        json!({ "permission": "push" })
    );
    // 없는 아이디는 초대를 보내지 않는다
    let none = h.call("invite_member", json!({ "username": "nobody-here" }));
    assert_eq!(
        none["failure"]["failure"]["why"],
        json!({ "kind": "no-such-user", "name": "nobody-here" }),
        "{none}"
    );
    assert!(
        h.fake
            .seen("PUT", "/repos/alice/2nd-brain/collaborators/nobody-here")
            .is_empty()
    );
}

#[test]
fn orgs_and_team_vaults_are_listed_with_the_login_token() {
    let h = Harness::new();
    let out = h.call("github_orgs", json!({}));
    assert_eq!(out["failure"]["why"], json!({ "kind": "login" }), "{out}");
    assert_eq!(h.requests(), 0, "signed out reaches nothing");
    h.sign_in();
    h.fake.reply_with(
        "GET",
        "/user/orgs?per_page=100",
        200,
        json!([{ "login": "acme" }]),
        &[("x-oauth-scopes", "repo, read:org")],
    );
    assert_eq!(
        h.call("github_orgs", json!({})),
        json!({ "status": "listed", "orgs": ["acme"] })
    );
    h.fake.reply(
        "GET",
        "/user/repos?affiliation=owner,collaborator,organization_member&sort=pushed&per_page=100",
        200,
        json!([{ "full_name": "acme/team", "clone_url": TEAM }]),
    );
    h.fake.reply(
        "GET",
        "/repos/acme/team/contents/VAULT_RULES.md",
        200,
        json!({}),
    );
    h.fake.reply(
        "GET",
        "/user/repository_invitations",
        200,
        json!([{ "id": 42, "repository": { "full_name": "lab/notes", "clone_url": "https://github.com/lab/notes.git" }, "inviter": { "login": "carol" } }]),
    );
    assert_eq!(
        h.call("github_team_vaults", json!({})),
        json!({
            "status": "listed",
            "vaults": [{ "fullName": "acme/team", "url": TEAM }],
            "invitations": [{ "id": 42, "fullName": "lab/notes", "url": "https://github.com/lab/notes.git", "inviter": "carol" }]
        })
    );
}

#[test]
fn a_pasted_address_is_cloned_and_opened_as_the_vault() {
    let h = Harness::new();
    // 주소가 아니면 받을 곳을 묻지도 않는다
    let bad = h.call("vault_import", json!({ "url": "hello" }));
    assert_eq!(bad["error"], json!({ "code": "not-repo-url" }), "{bad}");
    // 로그인 전에는 받지 않는다
    let anon = h.call("vault_import", json!({ "url": TEAM }));
    assert_eq!(anon["error"], json!({ "code": "need-login" }), "{anon}");

    h.sign_in();
    h.rewrite(TEAM, &h.team_bare("team.git"));
    let parent = h.root.join("into");
    fs::create_dir_all(&parent).unwrap();
    // 받을 곳을 고르지 않고 닫으면 그대로
    h.pick(None);
    let kept = h.call("vault_import", json!({ "url": TEAM }));
    assert_eq!(
        kept["vaultDir"],
        h.vault().to_string_lossy().as_ref(),
        "{kept}"
    );
    assert_eq!(kept["error"], Value::Null);
    assert!(!parent.join("team").exists());

    h.pick(Some(parent.clone()));
    let opened = h.call("vault_import", json!({ "url": "github.com/acme/team" }));
    assert_eq!(opened["error"], Value::Null, "{opened}");
    assert_eq!(opened["valid"], true);
    assert_eq!(
        opened["vaultDir"],
        parent.join("team").to_string_lossy().as_ref()
    );
    assert!(parent.join("team/wiki/INDEX.md").exists());
    assert_eq!(h.call("get_remote", json!({}))["url"], TEAM);
}

#[test]
fn a_failed_clone_keeps_the_open_vault_and_says_why() {
    let h = Harness::new();
    h.sign_in();
    h.rewrite(TEAM, &h.team_bare("team.git"));
    // 같은 이름 폴더에 남의 파일이 있다 — 받지 않고, 열려 있던 보관함은 그대로다
    let parent = h.root.join("into");
    fs::create_dir_all(parent.join("team")).unwrap();
    fs::write(parent.join("team/keep.txt"), "mine").unwrap();
    h.pick(Some(parent.clone()));
    let out = h.call("vault_import", json!({ "url": TEAM }));
    assert_eq!(
        out["error"],
        json!({ "code": "clone", "reason": { "kind": "exists", "name": "team" } }),
        "{out}"
    );
    assert_eq!(
        fs::read_to_string(parent.join("team/keep.txt")).unwrap(),
        "mine"
    );
    assert_eq!(out["vaultDir"], h.vault().to_string_lossy().as_ref());
}

#[test]
fn joining_from_the_list_accepts_the_invitation_after_the_folder_is_chosen() {
    let h = Harness::new();
    h.sign_in();
    h.rewrite(TEAM, &h.team_bare("team.git"));
    let parent = h.root.join("into");
    fs::create_dir_all(&parent).unwrap();
    let accept = "/user/repository_invitations/42";
    // 받을 곳을 고르지 않으면 초대는 그대로 남는다
    h.pick(None);
    h.call(
        "vault_join_team",
        json!({ "url": TEAM, "invitationId": 42 }),
    );
    assert!(h.fake.seen("PATCH", accept).is_empty());

    // 수락이 거절되면 받지 않는다
    h.fake.reply("PATCH", accept, 500, json!({}));
    h.pick(Some(parent.clone()));
    let refused = h.call(
        "vault_join_team",
        json!({ "url": TEAM, "invitationId": 42 }),
    );
    assert_eq!(
        refused["error"],
        json!({ "code": "invite", "failure": { "why": { "kind": "accept-failed", "status": 500 } } }),
        "{refused}"
    );
    assert!(!parent.join("team").exists());

    h.fake.reply("PATCH", accept, 204, Value::Null);
    h.pick(Some(parent.clone()));
    let joined = h.call(
        "vault_join_team",
        json!({ "url": TEAM, "invitationId": 42 }),
    );
    assert_eq!(joined["error"], Value::Null, "{joined}");
    assert_eq!(
        joined["vaultDir"],
        parent.join("team").to_string_lossy().as_ref()
    );
    // 목록에서 고른 보관함도 같은 길 — 초대 없이 들어가면 수락을 부르지 않는다
    let patches = h.fake.seen("PATCH", accept).len();
    h.pick(Some(h.root.join("into2")));
    fs::create_dir_all(h.root.join("into2")).unwrap();
    h.call("vault_join_team", json!({ "url": TEAM }));
    assert_eq!(h.fake.seen("PATCH", accept).len(), patches);
}
