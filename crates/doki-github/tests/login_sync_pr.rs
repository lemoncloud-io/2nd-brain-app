//! AC-24 — 가짜 GitHub 로 device flow 로그인·팀 받기·PR 열기를 하면 토큰은 github.com 으로 가는 git·REST 에만 실리고
//! 공개 저장소에는 올리지 않는다. 팀 저장소는 `https://github.com/team/vault.git` 를 로컬 bare 로 바꿔 쓰는(`insteadOf`) 보관함이다.
//! ui-hangul-ignore: 테스트
#![cfg(unix)]

#[path = "support/fake_github.rs"]
mod fake_github;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use doki_git::{FailureCause, Git, GitRuntime, SpawnOpts, host_target};
use doki_github::auth::{AuthFailure, DeviceAuth, MemoryStore, TokenStore};
use doki_github::share::{LiveShareDeps, ShareFailure, share_edits};
use doki_github::sync::{
    ConflictPick, ReceiveOpts, SyncSkip, conflict_sides, receive, resolve_conflict,
};
use doki_github::user::fetch_github_user;
use doki_github::{Endpoints, PushFailure, Visibility, remote};
use fake_github::FakeGithub;

const TEAM: &str = "https://github.com/team/vault.git";
const TOKEN: &str = "gho_team_secret";

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../src-tauri/resources/git")
        .join(host_target());
    let empty = std::env::temp_dir().join("doki-github-test-empty.gitconfig");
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

    fn signed_in(&self) -> bool {
        self.auth.token().is_some()
    }

    /// 내 보관함(origin = github 주소 → 로컬 bare) · bare · 동료 사본(origin = bare 경로)
    fn team(&self) -> (PathBuf, PathBuf, PathBuf) {
        let bare = self.root.join("team.git");
        let mine = self.root.join("mine");
        let mate = self.root.join("mate");
        fs::create_dir_all(&bare).unwrap();
        fs::create_dir_all(mine.join("wiki")).unwrap();
        self.run(&bare, &["init", "-q", "--bare", "-b", "main"]);
        self.run(&mine, &["init", "-q", "-b", "main"]);
        fs::write(mine.join("wiki/a.md"), "# A\n\nfirst\n").unwrap();
        self.commit_all(&mine, "init");
        self.run(&mine, &["remote", "add", "origin", TEAM]);
        let key = format!("url.{}.insteadOf", bare.to_string_lossy());
        self.run(&mine, &["config", &key, TEAM]);
        // 첫 올리기는 bare 경로로 바로 — 로그인과 무관한 준비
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

    fn receive(&self, vault: &Path) -> Result<doki_github::Received, doki_github::SyncFailure> {
        receive(
            &self.git,
            vault,
            ReceiveOpts {
                signed_in: self.signed_in(),
                fetch_timeout: None,
            },
            &|| false,
        )
    }

    fn deps<'a>(&'a self, vault: &'a Path, visibility: &'a Visibility) -> LiveShareDeps<'a> {
        LiveShareDeps {
            git: &self.git,
            vault,
            endpoints: &self.endpoints,
            token: self.auth.token(),
            visibility,
        }
    }
}

fn header_of(cmd: &std::process::Command) -> Option<String> {
    cmd.get_envs()
        .filter_map(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()))
        .find(|v| v.starts_with("AUTHORIZATION"))
}

#[test]
fn device_flow_stores_the_token_and_only_github_git_carries_it() {
    let w = world();
    let (mine, bare, _) = w.team();
    // 로그인 전 — github 로 가는 git 은 띄우지 않는다
    let run = w
        .git
        .spawn(&mine, &["fetch", "origin", "main"], &SpawnOpts::default())
        .unwrap_err();
    assert_eq!(run.failure, FailureCause::Login);
    assert_eq!(w.auth.finish(), Err(AuthFailure::StartFirst));

    w.fake.state.lock().unwrap().pending = 1;
    let start = w.auth.start().unwrap();
    assert_eq!(start.user_code, "WDJB-MJHT");
    assert_eq!(w.auth.finish(), Ok(()));
    assert_eq!(w.store.read().as_deref(), Some(TOKEN));
    assert_eq!(
        w.fake.seen("POST", "/login/oauth/access_token").len(),
        2,
        "one pending answer, then the token"
    );
    let user = fetch_github_user(&w.endpoints, w.auth.token().as_deref()).unwrap();
    assert_eq!((user.login.as_str(), user.id), ("mina", 4242));
    assert_eq!(
        w.fake.seen("GET", "/user")[0].auth.as_deref(),
        Some(format!("Bearer {TOKEN}").as_str())
    );

    // 토큰은 github.com 으로 가는 git 에만 — 로컬·다른 주소로 가는 git 의 환경에는 없다
    let to_github = w
        .git
        .spawn_command(&mine, &["fetch", "origin", "main"])
        .unwrap();
    assert!(
        header_of(&to_github).is_some(),
        "github remote carries the header"
    );
    let bare_path = bare.to_string_lossy().into_owned();
    let to_path = w
        .git
        .spawn_command(&mine, &["fetch", &bare_path, "main"])
        .unwrap();
    assert_eq!(header_of(&to_path), None);
    let elsewhere = w
        .git
        .spawn_command(&mine, &["ls-remote", "https://gitlab.com/team/vault.git"])
        .unwrap();
    assert_eq!(header_of(&elsewhere), None);
    let argv: Vec<String> = to_github
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert!(
        !argv.iter().any(|a| a.contains(TOKEN)),
        "never in argv: {argv:?}"
    );
    // 로그인한 뒤엔 실제로 받아 온다(insteadOf 로 bare)
    w.git
        .spawn(&mine, &["fetch", "origin", "main"], &SpawnOpts::default())
        .unwrap();

    w.auth.sign_out().unwrap();
    assert_eq!(w.store.read(), None);
    assert_eq!(
        w.git
            .spawn(&mine, &["fetch", "origin", "main"], &SpawnOpts::default())
            .unwrap_err()
            .failure,
        FailureCause::Login
    );

    // 거절하면 토큰 없이 끝난다
    w.fake.state.lock().unwrap().deny = true;
    w.auth.start().unwrap();
    assert_eq!(w.auth.finish(), Err(AuthFailure::Denied));
    assert_eq!(w.store.read(), None);
}

#[test]
fn receiving_saves_unsaved_edits_first_and_leaves_a_pending_draft_alone() {
    let w = world();
    let (mine, _, mate) = w.team();
    w.mate_pushes(&mate, "wiki/b.md", "# B\n\nfrom mate\n");
    fs::write(mine.join("wiki/a.md"), "# A\n\nmy unsaved edit\n").unwrap();

    // 로그인 전 — 다시 로그인하라고만 하고 아무것도 바꾸지 않는다
    let out = w.receive(&mine).unwrap();
    assert_eq!(out.skipped, Some(SyncSkip::SignedOut));
    assert!(!mine.join("wiki/b.md").exists());

    w.sign_in();
    let out = w.receive(&mine).unwrap();
    assert_eq!((out.received, out.skipped), (1, None), "{out:?}");
    assert_eq!(
        fs::read_to_string(mine.join("wiki/a.md")).unwrap(),
        "# A\n\nmy unsaved edit\n",
        "the unsaved edit survives the receive"
    );
    assert!(mine.join("wiki/b.md").exists());
    let log = w.run(&mine, &["log", "--format=%s", "-n", "5"]);
    let save = log
        .lines()
        .find(|l| l.starts_with("save: "))
        .expect("a save: commit");
    let saved = w.run(
        &mine,
        &["log", "--format=", "--name-only", "-n", "1", "--grep", save],
    );
    assert!(saved.contains("wiki/a.md"), "{saved}");
    assert_eq!(w.run(&mine, &["status", "--porcelain"]), "");

    // 승인 대기 중인 위키화 — 브랜치·작업 트리를 그대로 둔다
    w.run(&mine, &["switch", "-q", "-c", "app/ingest-2026-12-01"]);
    fs::write(mine.join("wiki/draft.md"), "# Draft\n").unwrap();
    w.commit_all(&mine, "wiki: draft");
    let tip = w.run(&mine, &["rev-parse", "HEAD"]);
    w.mate_pushes(&mate, "wiki/c.md", "# C\n");
    fs::write(mine.join("wiki/draft.md"), "# Draft\n\nstill editing\n").unwrap();
    let out = w.receive(&mine).unwrap();
    assert_eq!(out.skipped, Some(SyncSkip::ReviewPending));
    assert_eq!(w.run(&mine, &["rev-parse", "HEAD"]), tip);
    assert_eq!(
        w.run(&mine, &["branch", "--show-current"]).trim(),
        "app/ingest-2026-12-01"
    );
    assert_eq!(
        fs::read_to_string(mine.join("wiki/draft.md")).unwrap(),
        "# Draft\n\nstill editing\n"
    );
    assert!(!mine.join("wiki/c.md").exists());
}

#[test]
fn a_conflict_waits_for_a_pick_and_keeps_the_other_side() {
    let w = world();
    w.sign_in();
    let (mine, _, mate) = w.team();
    w.mate_pushes(&mate, "wiki/a.md", "# A\n\nteam line\n");
    fs::write(mine.join("wiki/a.md"), "# A\n\nmy line\n").unwrap();
    w.commit_all(&mine, "edit: wiki/a.md");

    let out = w.receive(&mine).unwrap();
    assert_eq!(out.conflicts, vec!["wiki/a.md".to_string()]);
    // 다시 받아도 같은 목록 — 자동 저장도 하지 않는다
    assert_eq!(
        w.receive(&mine).unwrap().conflicts,
        vec!["wiki/a.md".to_string()]
    );
    let sides = conflict_sides(&w.git, &mine, "wiki/a.md").unwrap();
    assert_eq!(sides.team.as_deref(), Some("# A\n\nteam line\n"));
    assert_eq!(sides.mine.as_deref(), Some("# A\n\nmy line\n"));
    assert!(conflict_sides(&w.git, &mine, "wiki/../x.md").is_err());

    let remaining = resolve_conflict(&w.git, &mine, "wiki/a.md", ConflictPick::Mine).unwrap();
    assert!(remaining.is_empty());
    assert_eq!(
        fs::read_to_string(mine.join("wiki/a.md")).unwrap(),
        "# A\n\nmy line\n"
    );
    let aside: Vec<String> = fs::read_dir(mine.join("wiki"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains("-충돌-팀것-"))
        .collect();
    assert_eq!(aside.len(), 1, "{aside:?}");
    assert_eq!(
        fs::read_to_string(mine.join("wiki").join(&aside[0])).unwrap(),
        "# A\n\nteam line\n"
    );
    assert_eq!(w.run(&mine, &["status", "--porcelain"]), "");
    assert!(!mine.join(".git/MERGE_HEAD").exists());
}

#[test]
fn edits_go_to_one_pull_request_and_a_public_repo_gets_nothing() {
    let w = world();
    let (mine, bare, _) = w.team();
    fs::write(mine.join("wiki/a.md"), "# A\n\nedited in the app\n").unwrap();
    w.commit_all(&mine, "edit: wiki/a.md");
    let visibility = Visibility::new(w.endpoints.clone());

    // 로그인 전에는 올리지 못한다
    assert_eq!(
        remote::push_vault(&w.git, &mine).unwrap_err(),
        PushFailure::Login
    );
    w.sign_in();

    // 공개 저장소 — 올리지도 PR 을 열지도 않는다
    w.fake.set_public("team/vault", true);
    let files = vec!["wiki/a.md".to_string()];
    let refused = share_edits(&w.git, &mine, &files, &w.deps(&mine, &visibility)).unwrap_err();
    assert_eq!(refused, ShareFailure::PublicRepo);
    let heads = w.run(
        &bare,
        &["for-each-ref", "--format=%(refname)", "refs/heads/"],
    );
    assert_eq!(heads.trim(), "refs/heads/main", "nothing pushed: {heads}");
    assert!(w.fake.seen("POST", "/repos/team/vault/pulls").is_empty());
    let asked = w.fake.seen("GET", "/repos/team/vault");
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].auth, None, "visibility is asked without the token");

    // 비공개로 바꾸면 — 작업 이름 하나로 올리고 PR 하나
    w.fake.set_public("team/vault", false);
    visibility.forget("https://github.com/team/vault");
    let sent = share_edits(&w.git, &mine, &files, &w.deps(&mine, &visibility)).unwrap();
    assert!(!sent.added);
    assert!(
        sent.share.branch.starts_with("app/edits-"),
        "{}",
        sent.share.branch
    );
    let pulls = w.fake.seen("POST", "/repos/team/vault/pulls");
    assert_eq!(pulls.len(), 1);
    assert_eq!(
        pulls[0].auth.as_deref(),
        Some(format!("Bearer {TOKEN}").as_str())
    );
    let body: serde_json::Value = serde_json::from_str(&pulls[0].body).unwrap();
    assert_eq!(body["head"], sent.share.branch.as_str());
    assert_eq!(body["base"], "main");
    assert_eq!(body["title"], "edit: wiki/a.md");
    let remote_ref = format!("refs/heads/{}", sent.share.branch);
    assert_eq!(
        w.run(&bare, &["rev-parse", &remote_ref]),
        w.run(&mine, &["rev-parse", "main"])
    );

    // 다음 수정은 열린 요청에 더한다 — 새 PR 없이 같은 이름으로 다시 올린다
    // 올리기가 원격 추적 이름(refs/remotes/origin/app/edits-…)도 남긴다 — 다음 보내기가 그것으로 "아직 기다림" 을 본다
    assert!(
        w.git
            .run(
                &mine,
                &[
                    "rev-parse",
                    "--verify",
                    "-q",
                    &format!("refs/remotes/origin/{}", sent.share.branch)
                ]
            )
            .is_ok()
    );
    fs::write(mine.join("wiki/a.md"), "# A\n\nedited twice\n").unwrap();
    w.commit_all(&mine, "edit: wiki/a.md");
    let again = share_edits(&w.git, &mine, &files, &w.deps(&mine, &visibility)).unwrap();
    assert!(again.added);
    assert_eq!(again.share, sent.share);
    assert_eq!(w.fake.seen("POST", "/repos/team/vault/pulls").len(), 1);
    assert_eq!(
        w.run(&bare, &["rev-parse", &remote_ref]),
        w.run(&mine, &["rev-parse", "main"])
    );
}
