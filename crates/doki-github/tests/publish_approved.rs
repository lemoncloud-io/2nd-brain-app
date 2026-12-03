//! AC-6·AC-7 — 승인한 것을 GitHub 에 보내기. 혼자 쓰는 내 저장소(구성원이 나뿐)는 받기 → 공개 검사 → 기본 줄기 올리기,
//! 구성원이 있는 팀 저장소는 작업 브랜치를 올리고 확인 요청(PR)을 열어 .git 아래 기억한다. 공개 저장소에는 아무것도 올리지 않는다.
//! 팀 저장소는 github 주소를 로컬 bare 로 바꿔 쓰는(`insteadOf`) 보관함이다. ui-hangul-ignore: 테스트
#![cfg(unix)]

#[path = "support/fake_github.rs"]
mod fake_github;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use doki_git::{Git, GitRuntime, SpawnOpts, host_target};
use doki_github::auth::{DeviceAuth, MemoryStore, TokenStore};
use doki_github::share::ShareFailure;
use doki_github::sync::{ReceiveOpts, SyncState, counts, receive};
use doki_github::{
    Endpoints, LivePublishDeps, PushFailure, TeamReview, Visibility, close_pull_request,
    publish_approved, unshare,
};
use fake_github::FakeGithub;
use serde_json::{Value, json};

/// 주인이 로그인한 나(가짜 GitHub 의 mina)인 저장소
const MINE: &str = "https://github.com/mina/vault.git";
const TOKEN: &str = "gho_team_secret";

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../src-tauri/resources/git")
        .join(host_target());
    let empty = std::env::temp_dir().join("doki-github-publish-empty.gitconfig");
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

struct World {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    git: Git,
    auth: Arc<DeviceAuth>,
    store: Arc<MemoryStore>,
    fake: FakeGithub,
    endpoints: Endpoints,
}

fn world() -> World {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let fake = FakeGithub::start(TOKEN);
    let endpoints = Endpoints::new(&fake.base, &fake.base);
    let store = Arc::new(MemoryStore::default());
    let auth = Arc::new(DeviceAuth::new(endpoints.clone(), store.clone()));
    let git = git();
    let source = Arc::clone(&auth);
    git.set_token_source(Arc::new(move || source.token()));
    World {
        _tmp: tmp,
        root,
        git,
        auth,
        store,
        fake,
        endpoints,
    }
}

impl World {
    fn run(&self, dir: &Path, args: &[&str]) -> String {
        self.git.run(dir, args).unwrap()
    }

    fn commit_all(&self, dir: &Path, message: &str) {
        self.run(dir, &["add", "-A"]);
        self.run(
            dir,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@x",
                "commit",
                "-q",
                "-m",
                message,
            ],
        );
    }

    fn sign_in(&self) {
        self.store.write(Some(TOKEN)).unwrap();
        self.auth.set_store(self.store.clone());
    }

    /// 내 보관함(origin = github 주소 → 로컬 bare) · bare · 동료 사본(origin = bare 경로)
    /// 내 보관함(origin = github 주소 → 로컬 bare) · bare · 동료 사본(origin = bare 경로).
    /// 내 보관함에는 승인해 병합한 작업 브랜치 `app/ingest-2026-12-01` 이 있다
    fn linked(&self) -> (PathBuf, PathBuf, PathBuf) {
        let bare = self.root.join("team.git");
        let mine = self.root.join("mine");
        let mate = self.root.join("mate");
        fs::create_dir_all(&bare).unwrap();
        fs::create_dir_all(mine.join("wiki")).unwrap();
        self.run(&bare, &["init", "-q", "--bare", "-b", "main"]);
        self.run(&mine, &["init", "-q", "-b", "main"]);
        fs::write(mine.join("wiki/a.md"), "# A\n\nfirst\n").unwrap();
        self.commit_all(&mine, "init");
        self.run(&mine, &["remote", "add", "origin", MINE]);
        let key = format!("url.{}.insteadOf", bare.to_string_lossy());
        self.run(&mine, &["config", &key, MINE]);
        let bare_path = bare.to_string_lossy().into_owned();
        self.git
            .spawn(
                &mine,
                &["push", "-q", &bare_path, "main:main"],
                &SpawnOpts::default(),
            )
            .unwrap();
        self.run(&mine, &["update-ref", "refs/remotes/origin/main", "main"]);
        self.git
            .spawn(
                &self.root,
                &["clone", "-q", &bare_path, "mate"],
                &SpawnOpts::default(),
            )
            .unwrap();
        // 승인 — 작업 브랜치 커밋을 기본 줄기에 병합했다
        self.run(&mine, &["switch", "-q", "-c", BRANCH]);
        fs::write(mine.join("wiki/b.md"), "# B\n\nnew page\n").unwrap();
        self.commit_all(&mine, "feat: ingest 1 clippings into wiki");
        self.run(&mine, &["switch", "-q", "main"]);
        self.run(
            &mine,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@x",
                "merge",
                "-q",
                "--no-ff",
                "-m",
                "merge",
                BRANCH,
            ],
        );
        (mine, bare, mate)
    }

    fn mate_pushes(&self, mate: &Path, rel: &str, text: &str) {
        fs::write(mate.join(rel), text).unwrap();
        self.commit_all(mate, &format!("mate: {rel}"));
        self.git
            .spawn(
                mate,
                &["push", "-q", "origin", "main"],
                &SpawnOpts::default(),
            )
            .unwrap();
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

    fn sync_state(&self, vault: &Path) -> SyncState {
        let received = receive(
            &self.git,
            vault,
            ReceiveOpts {
                signed_in: self.auth.token().is_some(),
                fetch_timeout: None,
            },
            &|| false,
        );
        SyncState::default()
            .with_received(received, 0.0)
            .with_counts(counts(&self.git, vault), true)
    }

    fn publish(&self, vault: &Path, visibility: &Visibility) -> doki_github::ApprovedShare {
        let sync = || self.sync_state(vault);
        let deps = LivePublishDeps {
            git: &self.git,
            vault,
            endpoints: &self.endpoints,
            token: self.auth.token(),
            login: Some("mina".into()),
            visibility,
            sync: &sync,
        };
        publish_approved(&self.git, vault, BRANCH, &deps)
    }

    fn head_of(&self, dir: &Path, reference: &str) -> String {
        self.run(dir, &["rev-parse", reference]).trim().to_string()
    }
}

const BRANCH: &str = "app/ingest-2026-12-01";

fn reviews_file(vault: &Path) -> Value {
    fs::read(vault.join(".git/2nd-brain-team-reviews.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null)
}

#[test]
fn publish_approved_on_my_own_repo_receives_then_pushes_the_default_branch() {
    let w = world();
    w.sign_in();
    let (mine, bare, mate) = w.linked();
    w.members(&["mina"]);
    // 팀 쪽에 내가 아직 안 받은 커밋 — 받지 않고 올리면 거절된다
    w.mate_pushes(&mate, "wiki/c.md", "# C\n");
    let visibility = Visibility::new(w.endpoints.clone());

    let shared = w.publish(&mine, &visibility);
    assert_eq!(
        shared,
        doki_github::ApprovedShare {
            published: Some("https://github.com/mina/vault".into()),
            ..Default::default()
        }
    );
    assert!(mine.join("wiki/c.md").is_file(), "team commit not received");
    assert_eq!(w.head_of(&bare, "main"), w.head_of(&mine, "main"));
    // 혼자 쓰는 저장소에는 확인 요청을 열지 않는다
    assert!(
        w.fake
            .seen_prefix("POST", "/repos/mina/vault/pulls")
            .is_empty()
    );
}

#[test]
fn publish_approved_on_a_public_own_repo_pushes_nothing() {
    let w = world();
    w.sign_in();
    let (mine, bare, _) = w.linked();
    w.members(&["mina"]);
    w.fake.set_public("mina/vault", true);
    let before = w.head_of(&bare, "main");
    let visibility = Visibility::new(w.endpoints.clone());

    let shared = w.publish(&mine, &visibility);
    assert_eq!(
        shared.publish_error,
        Some(PushFailure::PublicRepo),
        "{shared:?}"
    );
    assert_eq!(shared.published, None);
    assert_eq!(w.head_of(&bare, "main"), before);
}

#[test]
fn publish_approved_on_a_team_repo_opens_a_pull_request_and_remembers_it() {
    let w = world();
    w.sign_in();
    let (mine, bare, _) = w.linked();
    w.members(&["mina", "jun"]);
    let before = w.head_of(&bare, "main");
    let visibility = Visibility::new(w.endpoints.clone());

    let shared = w.publish(&mine, &visibility);
    let review = TeamReview {
        number: 1,
        url: "https://github.com/mina/vault/pull/1".into(),
    };
    assert_eq!(shared.team_review, Some(review.clone()), "{shared:?}");
    assert_eq!(shared.share_error, None);
    // 작업 브랜치만 올라가고 기본 줄기는 그대로 — 머지는 사람이 웹에서
    assert_eq!(w.head_of(&bare, BRANCH), w.head_of(&mine, BRANCH));
    assert_eq!(w.head_of(&bare, "main"), before);
    let sent = w.fake.seen("POST", "/repos/mina/vault/pulls");
    let body: Value = serde_json::from_str(&sent[0].body).unwrap();
    assert_eq!(body["head"], BRANCH);
    assert_eq!(body["base"], "main");
    assert_eq!(body["title"], "wiki: ingest-2026-12-01");
    assert_eq!(
        reviews_file(&mine),
        json!({ BRANCH: { "number": 1, "url": "https://github.com/mina/vault/pull/1" } })
    );
}

#[test]
fn publish_approved_on_a_public_team_repo_sends_nothing() {
    let w = world();
    w.sign_in();
    let (mine, bare, _) = w.linked();
    w.members(&["mina", "jun"]);
    w.fake.set_public("mina/vault", true);
    let visibility = Visibility::new(w.endpoints.clone());

    let shared = w.publish(&mine, &visibility);
    assert_eq!(
        shared.share_error,
        Some(ShareFailure::PublicRepo),
        "{shared:?}"
    );
    assert_eq!(shared.team_review, None);
    assert!(
        w.git
            .run(&bare, &["rev-parse", "--verify", "--quiet", BRANCH])
            .is_err()
    );
    assert!(
        w.fake
            .seen_prefix("POST", "/repos/mina/vault/pulls")
            .is_empty()
    );
}

#[test]
fn unshare_closes_the_pull_request_and_keeps_the_memory_when_it_cannot() {
    let w = world();
    w.sign_in();
    let (mine, _, _) = w.linked();
    w.members(&["mina", "jun"]);
    let visibility = Visibility::new(w.endpoints.clone());
    let shared = w.publish(&mine, &visibility);
    assert!(shared.team_review.is_some(), "{shared:?}");
    let token = w.auth.token();
    let close =
        |url: &str, number: u64| close_pull_request(&w.endpoints, token.as_deref(), url, number);

    // 닫지 못하면 기억을 지우지 않는다
    w.fake.reply(
        "PATCH",
        "/repos/mina/vault/pulls/1",
        403,
        json!({ "message": "Forbidden" }),
    );
    assert!(unshare(&w.git, &mine, BRANCH, &close).is_err());
    assert!(reviews_file(&mine).get(BRANCH).is_some());

    w.fake.state.lock().unwrap().canned.clear();
    unshare(&w.git, &mine, BRANCH, &close).unwrap();
    assert!(w.fake.state.lock().unwrap().closed.contains(&1));
    assert_eq!(reviews_file(&mine), json!({}));
    // 확인 중이 아닌 작업은 닫을 것이 없다
    unshare(&w.git, &mine, "app/ingest-other", &close).unwrap();
}

#[test]
fn unshare_without_a_remote_forgets_the_team_review() {
    let w = world();
    w.sign_in();
    let (mine, _, _) = w.linked();
    w.members(&["mina", "jun"]);
    let visibility = Visibility::new(w.endpoints.clone());
    assert!(w.publish(&mine, &visibility).team_review.is_some());
    // 팀 저장소 연결을 끊은 보관함 — 닫을 곳이 없으니 기억만 지운다(남기면 옛 요청을 계속 본다)
    w.run(&mine, &["remote", "remove", "origin"]);
    let close = |_: &str, _: u64| -> Result<(), doki_github::GithubFailure> {
        panic!("nothing to close without a remote")
    };
    unshare(&w.git, &mine, BRANCH, &close).unwrap();
    assert_eq!(reviews_file(&mine), json!({}));
}

#[test]
fn without_a_team_repo_nothing_is_sent() {
    let w = world();
    let dir = w.root.join("solo");
    fs::create_dir_all(&dir).unwrap();
    w.run(&dir, &["init", "-q", "-b", "main"]);
    fs::write(dir.join("a.md"), "a\n").unwrap();
    w.commit_all(&dir, "init");
    let visibility = Visibility::new(w.endpoints.clone());
    assert_eq!(
        w.publish(&dir, &visibility),
        doki_github::ApprovedShare::default()
    );
}
#[test]
fn my_own_repo_with_an_open_team_review_goes_through_a_pull_request() {
    let w = world();
    w.sign_in();
    let (mine, bare, _) = w.linked();
    w.members(&["mina"]);
    // 앞서 보낸 확인 요청이 아직 팀에 들어가지 않았다 — 기본 줄기를 바로 올리면 요청과 어긋난다
    w.git
        .spawn(
            &mine,
            &["push", "-q", "origin", BRANCH],
            &SpawnOpts::default(),
        )
        .unwrap();
    fs::write(
        mine.join(".git/2nd-brain-team-reviews.json"),
        json!({ BRANCH: { "number": 3, "url": "https://github.com/mina/vault/pull/3" } })
            .to_string(),
    )
    .unwrap();
    let before = w.head_of(&bare, "main");
    let visibility = Visibility::new(w.endpoints.clone());

    let shared = w.publish(&mine, &visibility);
    assert!(shared.team_review.is_some(), "{shared:?}");
    assert_eq!(shared.published, None);
    assert_eq!(w.head_of(&bare, "main"), before);
}

#[test]
fn my_own_repo_is_not_pushed_when_receiving_leaves_a_conflict() {
    let w = world();
    w.sign_in();
    let (mine, bare, mate) = w.linked();
    w.members(&["mina"]);
    // 같은 새 문서를 팀이 다르게 썼다 — 받기가 충돌을 남긴다
    w.mate_pushes(&mate, "wiki/b.md", "# B\n\ntheirs\n");
    let before = w.head_of(&bare, "main");
    let visibility = Visibility::new(w.endpoints.clone());

    let shared = w.publish(&mine, &visibility);
    assert_eq!(
        shared.publish_error,
        Some(PushFailure::Conflict),
        "{shared:?}"
    );
    assert_eq!(shared.published, None);
    assert_eq!(w.head_of(&bare, "main"), before);
}
