//! s04 첫 실행 GitHub 길 — 로그인한 사람이 "내 보관함 만들기" 를 누르면 템플릿 `lemoncloud-io/doki` 로 내 비공개
//! 저장소를 만들고 겹치지 않는 새 폴더로 받아 연다. 템플릿이 안 보이면 앱 뼈대 + 새 비공개 저장소.
//! GitHub 은 가짜, https 주소는 git 의 `insteadOf` 로 로컬 bare 로 바꿔 쓴다 — 네트워크 없이 돈다. ui-hangul-ignore: 테스트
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

const TOKEN: &str = "gho_starter_app";
const GENERATE: &str = "/repos/lemoncloud-io/doki/generate";
const DOKI: &str = "https://github.com/mina/doki.git";

type Hooks = Arc<Mutex<VecDeque<Box<dyn FnOnce() + Send>>>>;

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

fn skeleton() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../resources/vault-kit/projects/doki-app/vault-skeleton")
}

struct Harness {
    _app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    _tmp: tempfile::TempDir,
    root: PathBuf,
    config: PathBuf,
    fake: FakeGithub,
    plain: Arc<Git>,
    waits: Arc<Mutex<u32>>,
    hooks: Hooks,
}

impl Harness {
    fn new() -> Self {
        Self::with_settings(|_| {})
    }

    /// 앱을 켜기 전에 설정을 써 둔다(지난 실행이 기억한 것)
    fn with_settings(before: impl FnOnce(&SettingsStore)) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let config = root.join("gitconfig");
        fs::write(&config, "").unwrap();
        before(&SettingsStore::new(root.join("data")));
        let fake = FakeGithub::start(TOKEN);
        let plain = Arc::new(git(&config));
        let waits = Arc::new(Mutex::new(0u32));
        let hooks: Hooks = Arc::default();
        let (counted, queued) = (Arc::clone(&waits), Arc::clone(&hooks));
        let state = AppState::new(
            SettingsStore::new(root.join("data")),
            AppInfo::current("0"),
            |_, _| {},
        )
        .with_github(
            Endpoints::new(&fake.base, &fake.base),
            Arc::new(MemoryStore::default()),
        )
        .with_git(Some(git(&config)))
        .with_skeleton(Some(skeleton()))
        .with_vault_parent(Some(root.join("Documents")))
        // 다시 받기 전 쉬는 자리 — 시험은 쉬지 않고 센다. 걸어 둔 일이 있으면 그때 한다(막 만든 저장소가 차는 것)
        .with_clone_wait(Arc::new(move || {
            *counted.lock().unwrap() += 1;
            let next = queued.lock().unwrap().pop_front();
            if let Some(hook) = next {
                hook();
            }
        }));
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
            _tmp: tmp,
            root,
            config,
            fake,
            plain,
            waits,
            hooks,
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

    fn sign_in(&self) {
        let start = self.call("github_auth_start", json!({}));
        assert_eq!(start["status"], "started", "{start}");
        let done = self.call("github_auth_finish", json!({}));
        assert_eq!(done["status"], "signed-in", "{done}");
    }

    fn start(&self) -> Value {
        self.call(
            "vault_create_starter",
            json!({ "pickParent": false, "github": true }),
        )
    }

    fn documents(&self) -> PathBuf {
        self.root.join("Documents")
    }

    /// GitHub 주소를 이 bare 로 바꿔 쓴다
    fn rewrite(&self, github_url: &str, bare: &Path) {
        let key = format!("url.{}.insteadOf", bare.to_string_lossy());
        let file = self.config.to_string_lossy().into_owned();
        self.plain
            .run(&self.root, &["config", "--file", &file, &key, github_url])
            .unwrap();
    }

    fn empty_bare(&self, name: &str) -> PathBuf {
        self.plain
            .run(&self.root, &["init", "-q", "--bare", "-b", "main", name])
            .unwrap();
        self.root.join(name)
    }

    /// 템플릿으로 만든 저장소처럼 — 보관함 뼈대를 bare 에 올린다
    fn fill(plain: &Git, root: &Path, bare: &Path) {
        let seed = root.join(format!(
            "seed-{}",
            bare.file_name().unwrap().to_string_lossy()
        ));
        fs::create_dir_all(&seed).unwrap();
        doki_vault::create_vault(plain, &seed, &skeleton(), None).expect("seed vault");
        let path = bare.to_string_lossy().into_owned();
        plain
            .spawn(
                &seed,
                &["push", "-q", &path, "main:main"],
                &SpawnOpts::default(),
            )
            .unwrap();
    }

    fn vault_bare(&self, name: &str) -> PathBuf {
        let bare = self.empty_bare(name);
        Self::fill(&self.plain, &self.root, &bare);
        bare
    }

    fn generated(&self) -> Vec<Value> {
        self.fake
            .seen("POST", GENERATE)
            .iter()
            .map(|s| serde_json::from_str(&s.body).unwrap())
            .collect()
    }

    fn remembered(&self) -> Option<String> {
        SettingsStore::new(self.root.join("data"))
            .load()
            .onboarding_repo()
    }

    fn waits(&self) -> u32 {
        *self.waits.lock().unwrap()
    }

    fn head_of(&self, dir: &Path, rev: &str) -> String {
        self.plain
            .run(dir, &["rev-parse", rev])
            .unwrap()
            .trim()
            .to_string()
    }
}

fn starter(status: &Value) -> &Value {
    assert_eq!(status["error"], Value::Null, "{status}");
    assert_eq!(status["valid"], true, "{status}");
    &status["starter"]
}

#[test]
fn a_signed_in_first_run_makes_my_private_repo_from_the_template_and_opens_it() {
    let h = Harness::with_settings(|s| {
        s.update(|s| s.set_onboarding_purpose("여행 계획")).unwrap();
    });
    h.sign_in();
    let bare = h.vault_bare("doki.git");
    h.rewrite(DOKI, &bare);

    let status = h.start();
    assert_eq!(
        starter(&status),
        &json!({ "via": "template", "repo": "mina/doki", })
    );
    let dir = h.documents().join("Doki");
    assert_eq!(status["vaultDir"], dir.to_string_lossy().as_ref());
    assert!(dir.join("VAULT_RULES.md").is_file());

    let sent = h.generated();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["owner"], "mina");
    assert_eq!(sent[0]["name"], "doki");
    assert_eq!(sent[0]["private"], true);
    assert_eq!(
        h.fake.seen("POST", GENERATE)[0].auth.as_deref(),
        Some(format!("Bearer {TOKEN}").as_str())
    );
    // 받았으니 기억은 지운다
    assert_eq!(h.remembered(), None);
    // 방향 문서 커밋까지 올렸다 — 혼자 쓰는 저장소에 "팀에 확인 요청 보내기" 가 뜨지 않게
    assert_eq!(
        h.head_of(&dir, "HEAD"),
        h.head_of(&bare, "refs/heads/main"),
        "purpose commit pushed"
    );
}

#[test]
fn a_taken_name_moves_on_to_the_next_number() {
    let h = Harness::new();
    h.sign_in();
    h.fake
        .state
        .lock()
        .unwrap()
        .owned
        .insert("mina/doki".into());
    let bare = h.vault_bare("doki-2.git");
    h.rewrite("https://github.com/mina/doki-2.git", &bare);

    let status = h.start();
    assert_eq!(starter(&status)["repo"], "mina/doki-2");
    let names: Vec<Value> = h.generated().iter().map(|b| b["name"].clone()).collect();
    assert_eq!(names, vec![json!("doki"), json!("doki-2")]);
}

#[test]
fn a_fresh_repo_that_is_still_empty_is_received_on_a_later_try() {
    let h = Harness::new();
    h.sign_in();
    let bare = h.empty_bare("doki.git");
    h.rewrite(DOKI, &bare);
    // 첫 받기는 빈 저장소 — 쉬는 사이 GitHub 이 템플릿 내용을 채운다
    let (plain, root, filled) = (Arc::clone(&h.plain), h.root.clone(), bare.clone());
    h.hooks
        .lock()
        .unwrap()
        .push_back(Box::new(move || Harness::fill(&plain, &root, &filled)));

    let status = h.start();
    assert_eq!(starter(&status)["via"], "template");
    assert_eq!(h.waits(), 1);
    assert_eq!(h.generated().len(), 1);
}

#[test]
fn a_failed_clone_remembers_the_repo_and_the_retry_receives_it_without_making_another() {
    let h = Harness::new();
    h.sign_in();
    // 끝내 비어 있는 저장소 — 다섯 번 받고(네 번 쉬고) 실패를 돌려준다
    let bare = h.empty_bare("doki.git");
    h.rewrite(DOKI, &bare);

    let failed = h.start();
    assert_eq!(failed["error"]["code"], "clone", "{failed}");
    assert_eq!(failed["error"]["reason"]["kind"], "empty", "{failed}");
    assert_eq!(failed["starter"], Value::Null);
    assert_eq!(h.waits(), 4);
    assert_eq!(h.remembered().as_deref(), Some("mina/doki"));
    // 말없이 이 컴퓨터에만 만들지 않았다 — 빈 폴더도 남기지 않는다
    assert!(!h.documents().join("Doki").exists());

    Harness::fill(&h.plain, &h.root, &bare);
    let again = h.start();
    assert_eq!(starter(&again)["repo"], "mina/doki");
    assert_eq!(h.generated().len(), 1, "no second repo");
    assert_eq!(h.remembered(), None);
}

#[test]
fn another_accounts_remembered_repo_is_not_received() {
    let h = Harness::with_settings(|s| {
        s.update(|s| s.set_onboarding_repo(Some("someone/doki")))
            .unwrap();
    });
    h.sign_in();
    let bare = h.vault_bare("doki.git");
    h.rewrite(DOKI, &bare);

    let status = h.start();
    assert_eq!(starter(&status)["repo"], "mina/doki");
    assert_eq!(h.generated().len(), 1);
}

#[test]
fn my_remembered_repo_that_is_gone_is_forgotten() {
    let h = Harness::with_settings(|s| {
        s.update(|s| s.set_onboarding_repo(Some("Mina/doki")))
            .unwrap();
    });
    h.sign_in();
    // 사람이 지운 저장소 — GitHub 은 404 로 답한다(가짜 서버가 git 요청에 404)
    let gone = format!("{}/gone/doki.git", h.fake.base);
    h.rewrite("https://github.com/Mina/doki.git", Path::new(&gone));

    let failed = h.start();
    assert_eq!(failed["error"]["code"], "clone", "{failed}");
    assert_eq!(failed["error"]["reason"]["kind"], "not-found", "{failed}");
    assert!(h.generated().is_empty(), "the remembered repo is received");
    assert_eq!(h.remembered(), None, "a repo someone deleted is forgotten");
}

#[test]
fn without_a_checked_login_nothing_is_made_on_this_computer() {
    let h = Harness::new();
    let status = h.start();
    assert_eq!(status["error"]["code"], "login-unchecked", "{status}");
    assert_eq!(status["starter"], Value::Null);
    assert!(!h.documents().join("Doki").exists());

    h.sign_in();
    h.fake
        .reply("GET", "/user", 401, json!({ "message": "Bad credentials" }));
    let status = h.start();
    assert_eq!(status["error"]["code"], "login-unchecked", "{status}");
    assert!(!h.documents().join("Doki").exists());
    assert!(h.generated().is_empty());
}

#[test]
fn a_hidden_template_falls_back_to_the_skeleton_and_my_new_private_repo() {
    let h = Harness::new();
    h.sign_in();
    h.fake
        .reply("POST", GENERATE, 404, json!({ "message": "Not Found" }));
    h.fake
        .reply("POST", "/user/repos", 201, json!({ "clone_url": DOKI }));
    let bare = h.empty_bare("doki.git");
    h.rewrite(DOKI, &bare);

    let status = h.start();
    assert_eq!(
        starter(&status),
        &json!({ "via": "skeleton", "repo": "mina/doki", })
    );
    let created: Value = serde_json::from_str(&h.fake.seen("POST", "/user/repos")[0].body).unwrap();
    assert_eq!(created["name"], "doki");
    assert_eq!(created["private"], true);
    let dir = h.documents().join("Doki");
    assert_eq!(
        h.head_of(&dir, "HEAD"),
        h.head_of(&bare, "refs/heads/main"),
        "the skeleton vault is pushed"
    );
}

#[test]
fn the_skeleton_vault_opens_even_when_making_the_repo_fails() {
    let h = Harness::new();
    h.sign_in();
    h.fake
        .reply("POST", GENERATE, 404, json!({ "message": "Not Found" }));
    h.fake
        .reply("POST", "/user/repos", 500, json!({ "message": "boom" }));

    let status = h.start();
    let starter = starter(&status);
    assert_eq!(starter["via"], "skeleton");
    assert_eq!(starter["repo"], Value::Null);
    assert_eq!(starter["publishError"]["kind"], "repo", "{starter}");
    assert_eq!(
        starter["publishError"]["failure"]["why"],
        json!({ "kind": "create-failed", "status": 500 })
    );
}

#[test]
fn a_repo_that_is_not_a_vault_is_forgotten_so_the_next_try_makes_a_new_one() {
    let h = Harness::new();
    h.sign_in();
    // 보관함 뼈대가 없는 저장소 — 다시 받아도 같다
    let bare = h.empty_bare("doki.git");
    let seed = h.root.join("plain");
    fs::create_dir_all(&seed).unwrap();
    fs::write(seed.join("README.md"), "hi").unwrap();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["add", "."],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "x",
        ],
    ] {
        h.plain.run(&seed, args).unwrap();
    }
    let path = bare.to_string_lossy().into_owned();
    h.plain
        .spawn(
            &seed,
            &["push", "-q", &path, "main:main"],
            &SpawnOpts::default(),
        )
        .unwrap();
    h.rewrite(DOKI, &bare);

    let failed = h.start();
    assert_eq!(failed["error"]["reason"]["kind"], "not-vault", "{failed}");
    assert_eq!(h.waits(), 0, "not retried");
    assert_eq!(h.remembered(), None);
    assert!(!h.documents().join("Doki").exists());
}

#[test]
fn the_skeleton_vault_opens_with_the_repo_even_when_the_first_push_fails() {
    let h = Harness::new();
    h.sign_in();
    h.fake
        .reply("POST", GENERATE, 404, json!({ "message": "Not Found" }));
    h.fake
        .reply("POST", "/user/repos", 201, json!({ "clone_url": DOKI }));
    // 이미 내용이 있는 저장소 — 앱은 남의 내용 위에 올리지 않는다
    let bare = h.vault_bare("doki.git");
    h.rewrite(DOKI, &bare);

    let status = h.start();
    let starter = starter(&status);
    assert_eq!(starter["via"], "skeleton");
    assert_eq!(starter["repo"], "mina/doki");
    assert_eq!(
        starter["publishError"],
        json!({ "kind": "push", "reason": { "kind": "repo-not-empty" } })
    );
}

#[test]
fn an_existing_doki_folder_does_not_block_receiving() {
    let h = Harness::new();
    h.sign_in();
    // macOS 는 대소문자를 가리지 않는다 — 저장소 이름(doki) 폴더로 받으면 이 Doki 와 겹친다
    fs::create_dir_all(h.documents().join("Doki")).unwrap();
    fs::write(h.documents().join("Doki/note.md"), "mine").unwrap();
    let bare = h.vault_bare("doki.git");
    h.rewrite(DOKI, &bare);

    let status = h.start();
    assert_eq!(starter(&status)["repo"], "mina/doki");
    assert_eq!(
        status["vaultDir"],
        h.documents().join("Doki-2").to_string_lossy().as_ref()
    );
    assert_eq!(
        fs::read_to_string(h.documents().join("Doki/note.md")).unwrap(),
        "mine"
    );
}
