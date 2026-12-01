//! AC-51 — 팀 저장소 만들기·초대·참여·조직/팀 보관함 목록·받기(clone). 가짜 GitHub 로 부르고 받은 요청을 본다.
//! 공개 저장소는 절대 만들지 않는다(`private: true` 고정) — 가짜 서버가 받은 요청 본문으로 단언한다.
//! 옛 판 `main/github/repos.test.ts`·`main/vault/clone-service.test.ts` 의 사례를 빠짐없이 옮겼다. ui-hangul-ignore: 테스트
#![cfg(unix)]

#[path = "support/fake_github.rs"]
mod fake_github;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use doki_git::{FailureCause, Git, GitFailure, GitRuntime, SpawnOpts, host_target};
use doki_github::clone::{CloneFailure, clone_failure, clone_vault, repo_folder_name};
use doki_github::repos::{
    InviteState, RepoFailure, RepoWhy, TeamInvitation, TeamVault, accept_invitation,
    create_team_repo, invite_member, list_orgs, list_team_vaults,
};
use doki_github::{Endpoints, remote};
use fake_github::FakeGithub;
use serde_json::{Value, json};

const TOKEN: &str = "gho_team_repo";
const REPOS: &str =
    "/user/repos?affiliation=owner,collaborator,organization_member&sort=pushed&per_page=100";
const INVITES: &str = "/user/repository_invitations";
const ORGS: &str = "/user/orgs?per_page=100";
const TEAM: &str = "https://github.com/acme/team.git";

fn fake() -> (FakeGithub, Endpoints) {
    let fake = FakeGithub::start(TOKEN);
    let endpoints = Endpoints::new(&fake.base, &fake.base);
    (fake, endpoints)
}

fn why<T: std::fmt::Debug>(result: Result<T, RepoFailure>) -> RepoFailure {
    result.expect_err("should fail")
}

fn requests(fake: &FakeGithub) -> usize {
    fake.state.lock().unwrap().seen.len()
}

// ---- 조직 목록 ----

#[test]
fn orgs_are_listed_by_name() {
    let (fake, e) = fake();
    fake.reply_with(
        "GET",
        ORGS,
        200,
        json!([{ "login": "acme" }, { "login": "lab" }, { "login": "../x" }, { "id": 3 }]),
        &[("x-oauth-scopes", "repo, read:org")],
    );
    assert_eq!(list_orgs(&e, Some(TOKEN)).unwrap(), ["acme", "lab"]);
    let seen = fake.seen("GET", ORGS);
    assert_eq!(
        seen[0].auth.as_deref(),
        Some(format!("Bearer {TOKEN}").as_str())
    );
}

#[test]
fn orgs_ask_to_sign_in_again_without_the_org_scope_or_with_403() {
    // 이 기능 전 로그인은 read:org 가 없다 — 조직은 다시 로그인해야 보이고 내 계정 만들기는 그대로 된다
    let (fake, e) = fake();
    fake.reply("GET", ORGS, 403, json!({ "message": "Forbidden" }));
    assert_eq!(why(list_orgs(&e, Some(TOKEN))).why, RepoWhy::ReloginOrgs);
    fake.reply_with("GET", ORGS, 200, json!([]), &[("x-oauth-scopes", "repo")]);
    assert_eq!(why(list_orgs(&e, Some(TOKEN))).why, RepoWhy::ReloginOrgs);
    // admin:org 도 읽을 수 있다 — 권한 목록 헤더가 없어도(GitHub App 토큰 등) 막지 않는다
    fake.reply_with(
        "GET",
        ORGS,
        200,
        json!([{ "login": "acme" }]),
        &[("x-oauth-scopes", "admin:org")],
    );
    assert_eq!(list_orgs(&e, Some(TOKEN)).unwrap(), ["acme"]);
    fake.reply("GET", ORGS, 200, json!([{ "login": "lab" }]));
    assert_eq!(list_orgs(&e, Some(TOKEN)).unwrap(), ["lab"]);
}

#[test]
fn orgs_say_signed_out_on_401_and_retry_on_other_failures() {
    let (fake, e) = fake();
    fake.reply("GET", ORGS, 401, json!({}));
    assert_eq!(why(list_orgs(&e, Some(TOKEN))).why, RepoWhy::SignedOut);
    fake.reply("GET", ORGS, 500, json!({ "message": "boom" }));
    let failure = why(list_orgs(&e, Some(TOKEN)));
    assert_eq!(
        (failure.why, failure.detail.as_deref()),
        (RepoWhy::OrgsFailed, Some("boom"))
    );
}

#[test]
fn unreached_github_says_login_or_offline() {
    let (fake, e) = fake();
    assert_eq!(why(list_orgs(&e, None)).why, RepoWhy::Login);
    assert_eq!(requests(&fake), 0, "no token, no request");
    let dead = Endpoints::new("http://127.0.0.1:1", "http://127.0.0.1:1");
    assert_eq!(why(list_orgs(&dead, Some(TOKEN))).why, RepoWhy::Offline);
}

// ---- 팀 저장소 만들기 ----

fn created(url: &str) -> Value {
    json!({ "clone_url": url })
}

#[test]
fn a_private_repo_is_created_under_my_account() {
    let (fake, e) = fake();
    fake.reply(
        "POST",
        "/user/repos",
        201,
        created("https://github.com/alice/2nd-brain.git"),
    );
    let url = create_team_repo(&e, Some(TOKEN), None, "  2nd-brain ").unwrap();
    assert_eq!(url, "https://github.com/alice/2nd-brain.git");
    let sent = fake.seen("POST", "/user/repos");
    assert_eq!(sent.len(), 1);
    let body: Value = serde_json::from_str(&sent[0].body).unwrap();
    // 공개 저장소는 절대 만들지 않는다
    assert_eq!(body["private"], json!(true), "{body}");
    assert_eq!(body["name"], "2nd-brain");
}

#[test]
fn an_org_repo_goes_under_the_org_and_is_private_too() {
    let (fake, e) = fake();
    fake.reply("POST", "/orgs/acme/repos", 201, created(TEAM));
    assert_eq!(
        create_team_repo(&e, Some(TOKEN), Some("acme"), "team").unwrap(),
        TEAM
    );
    let body: Value = serde_json::from_str(&fake.seen("POST", "/orgs/acme/repos")[0].body).unwrap();
    assert_eq!(body["private"], json!(true), "{body}");
}

#[test]
fn an_org_that_blocks_the_app_gets_a_settings_link_and_githubs_words() {
    let (fake, e) = fake();
    fake.reply(
        "POST",
        "/orgs/acme/repos",
        403,
        json!({ "message": "Although you appear to have the correct authorization credentials, the `acme` organization has enabled OAuth App access restrictions" }),
    );
    let failure = why(create_team_repo(&e, Some(TOKEN), Some("acme"), "team"));
    assert_eq!(failure.why, RepoWhy::OrgBlocksApp { org: "acme".into() });
    assert_eq!(
        failure.link.as_deref(),
        Some("https://github.com/organizations/acme/settings/oauth_application_policy")
    );
    assert!(
        failure
            .detail
            .unwrap()
            .contains("OAuth App access restrictions")
    );
}

#[test]
fn the_same_name_is_refused_as_already_existing() {
    let (fake, e) = fake();
    fake.reply(
        "POST",
        "/user/repos",
        422,
        json!({ "message": "Repository creation failed.", "errors": [{ "message": "name already exists on this account" }] }),
    );
    let failure = why(create_team_repo(&e, Some(TOKEN), None, "2nd-brain"));
    assert_eq!(failure.why, RepoWhy::RepoExists);
    assert_eq!(
        failure.detail.as_deref(),
        Some("Repository creation failed. · name already exists on this account")
    );
}

#[test]
fn other_create_failures_say_what_to_do() {
    let (fake, e) = fake();
    let acme = || RepoWhy::OrgNoRight { org: "acme".into() };
    // 조직 403·404 — OAuth 제한 문구가 없으면 조직 설정 주소가 아니라 권한을 말한다
    let cases: [(Option<&str>, u16, Value, RepoWhy); 5] = [
        (None, 401, json!({}), RepoWhy::SignedOut),
        (Some("acme"), 403, json!({ "message": "Forbidden" }), acme()),
        (Some("acme"), 404, json!({ "message": "Not Found" }), acme()),
        (None, 201, json!({}), RepoWhy::NoRepoUrl),
        (None, 500, json!({}), RepoWhy::CreateFailed { status: 500 }),
    ];
    for (org, status, body, expected) in cases {
        let path = org.map_or("/user/repos".to_string(), |o| format!("/orgs/{o}/repos"));
        fake.reply("POST", &path, status, body);
        let failure = why(create_team_repo(&e, Some(TOKEN), org, "team"));
        assert_eq!(failure.why, expected, "{status}");
        assert_eq!(failure.link, None, "{status}");
    }
}

#[test]
fn bad_repo_names_and_orgs_are_never_sent() {
    let (fake, e) = fake();
    for name in ["", "../x", "a b", &"-".repeat(101), ".", ".."] {
        assert_eq!(
            why(create_team_repo(&e, Some(TOKEN), None, name)).why,
            RepoWhy::BadRepoName,
            "{name:?}"
        );
    }
    assert_eq!(
        why(create_team_repo(&e, Some(TOKEN), Some("a/b"), "team")).why,
        RepoWhy::NoOrg
    );
    assert_eq!(
        why(create_team_repo(&e, None, None, "x")).why,
        RepoWhy::Login
    );
    assert_eq!(requests(&fake), 0, "nothing reached GitHub");
}

// ---- 초대 ----

#[test]
fn an_existing_user_is_invited_with_write_access() {
    let (fake, e) = fake();
    let put = "/repos/acme/team/collaborators/bob";
    fake.reply("GET", "/users/bob", 200, json!({ "login": "bob", "id": 9 }));
    fake.reply("PUT", put, 201, json!({ "id": 1 }));
    assert_eq!(
        invite_member(&e, Some(TOKEN), TEAM, " bob ").unwrap(),
        InviteState::Invited
    );
    assert_eq!(
        serde_json::from_str::<Value>(&fake.seen("PUT", put)[0].body).unwrap(),
        json!({ "permission": "push" })
    );
    fake.reply("PUT", put, 204, Value::Null);
    assert_eq!(
        invite_member(&e, Some(TOKEN), TEAM, "bob").unwrap(),
        InviteState::Already
    );
}

#[test]
fn an_unknown_user_gets_no_invite() {
    // 오타를 그대로 보내면 엉뚱한 사람이 초대받을 수 있다 — 먼저 있는 아이디인지 본다
    let (fake, e) = fake();
    let failure = why(invite_member(&e, Some(TOKEN), TEAM, "nobody-here"));
    assert_eq!(
        failure.why,
        RepoWhy::NoSuchUser {
            name: "nobody-here".into()
        }
    );
    assert_eq!(requests(&fake), 1);
}

#[test]
fn bad_usernames_are_not_even_looked_up() {
    let (fake, e) = fake();
    for name in ["", "-bob", "bob/../x", "@bob"] {
        assert_eq!(
            why(invite_member(&e, Some(TOKEN), TEAM, name)).why,
            RepoWhy::BadUsername
        );
    }
    assert_eq!(
        why(invite_member(
            &e,
            Some(TOKEN),
            "https://example.com/acme/team",
            "bob"
        ))
        .why,
        RepoWhy::NotGithubRepo
    );
    assert_eq!(requests(&fake), 0);
}

#[test]
fn an_unchecked_user_or_a_missing_right_is_told_plainly() {
    let (fake, e) = fake();
    let put = "/repos/acme/team/collaborators/bob";
    fake.reply("GET", "/users/bob", 502, json!({}));
    assert_eq!(
        why(invite_member(&e, Some(TOKEN), TEAM, "bob")).why,
        RepoWhy::UserCheckFailed { status: 502 }
    );
    assert_eq!(requests(&fake), 1, "no invite after a failed check");
    fake.reply("GET", "/users/bob", 200, json!({ "login": "bob", "id": 9 }));
    fake.reply(
        "PUT",
        put,
        403,
        json!({ "message": "Must have admin rights to Repository." }),
    );
    let failure = why(invite_member(&e, Some(TOKEN), TEAM, "bob"));
    assert_eq!(failure.why, RepoWhy::NoInviteRight);
    assert_eq!(
        failure.detail.as_deref(),
        Some("Must have admin rights to Repository.")
    );
    fake.reply("PUT", put, 500, json!({}));
    assert_eq!(
        why(invite_member(&e, Some(TOKEN), TEAM, "bob")).why,
        RepoWhy::InviteFailed { status: 500 }
    );
    fake.reply("PUT", put, 401, json!({}));
    assert_eq!(
        why(invite_member(&e, Some(TOKEN), TEAM, "bob")).why,
        RepoWhy::SignedOut
    );
}

// ---- 조직·팀 보관함 목록 ----

fn repo(full: &str) -> Value {
    json!({ "full_name": full, "clone_url": format!("https://github.com/{full}.git") })
}

fn vault_mark(full: &str) -> String {
    format!("/repos/{full}/contents/VAULT_RULES.md")
}

#[test]
fn only_vaults_are_listed_with_the_invitations() {
    let (fake, e) = fake();
    fake.reply(
        "GET",
        REPOS,
        200,
        json!([repo("acme/team"), repo("alice/code")]),
    );
    fake.reply(
        "GET",
        &vault_mark("acme/team"),
        200,
        json!({ "name": "VAULT_RULES.md" }),
    );
    fake.reply(
        "GET",
        INVITES,
        200,
        json!([{ "id": 42, "repository": repo("lab/notes"), "inviter": { "login": "carol" } }]),
    );
    let listed = list_team_vaults(&e, Some(TOKEN)).unwrap();
    assert_eq!(
        listed.vaults,
        [TeamVault {
            full_name: "acme/team".into(),
            url: TEAM.into()
        }]
    );
    assert_eq!(
        listed.invitations,
        [TeamInvitation {
            id: 42,
            full_name: "lab/notes".into(),
            url: "https://github.com/lab/notes.git".into(),
            inviter: "carol".into()
        }]
    );
}

#[test]
fn at_most_the_thirty_latest_repos_are_looked_at() {
    let (fake, e) = fake();
    let many: Vec<Value> = (0..40).map(|i| repo(&format!("acme/r{i}"))).collect();
    fake.reply("GET", REPOS, 200, Value::Array(many));
    fake.reply("GET", INVITES, 200, json!([]));
    let listed = list_team_vaults(&e, Some(TOKEN)).unwrap();
    assert!(listed.vaults.is_empty());
    assert_eq!(fake.seen_prefix("GET", "/repos/").len(), 30);
}

#[test]
fn clone_urls_that_are_not_github_https_are_dropped() {
    let (fake, e) = fake();
    fake.reply(
        "GET",
        REPOS,
        200,
        json!([{ "full_name": "acme/team", "clone_url": "git@github.com:acme/team.git" }]),
    );
    fake.reply("GET", &vault_mark("acme/team"), 200, json!({}));
    fake.reply("GET", INVITES, 200, json!([]));
    let listed = list_team_vaults(&e, Some(TOKEN)).unwrap();
    assert!(listed.vaults.is_empty() && listed.invitations.is_empty());
}

#[test]
fn the_name_is_read_from_the_clone_url_not_from_the_api_name() {
    let (fake, e) = fake();
    fake.reply(
        "GET",
        REPOS,
        200,
        json!([{ "full_name": "../x", "clone_url": TEAM }]),
    );
    fake.reply("GET", &vault_mark("acme/team"), 200, json!({}));
    fake.reply("GET", INVITES, 200, json!([]));
    assert_eq!(
        list_team_vaults(&e, Some(TOKEN)).unwrap().vaults,
        [TeamVault {
            full_name: "acme/team".into(),
            url: TEAM.into()
        }]
    );
}

#[test]
fn a_failed_invitation_read_still_shows_the_vaults() {
    let (fake, e) = fake();
    fake.reply("GET", REPOS, 200, json!([repo("acme/team")]));
    fake.reply("GET", &vault_mark("acme/team"), 200, json!({}));
    fake.reply("GET", INVITES, 500, json!({}));
    let listed = list_team_vaults(&e, Some(TOKEN)).unwrap();
    assert_eq!(listed.vaults.len(), 1);
    assert!(listed.invitations.is_empty());
}

#[test]
fn not_one_vault_check_going_through_is_a_retry_not_an_empty_list() {
    let (fake, e) = fake();
    fake.reply("GET", REPOS, 200, json!([repo("acme/team")]));
    fake.reply(
        "GET",
        &vault_mark("acme/team"),
        403,
        json!({ "message": "rate limit" }),
    );
    fake.reply("GET", INVITES, 200, json!([]));
    assert_eq!(
        why(list_team_vaults(&e, Some(TOKEN))).why,
        RepoWhy::VaultCheckFailed
    );
}

#[test]
fn listing_failures_and_a_missing_login() {
    let (fake, e) = fake();
    fake.reply("GET", REPOS, 500, json!({}));
    fake.reply("GET", INVITES, 200, json!([]));
    assert_eq!(
        why(list_team_vaults(&e, Some(TOKEN))).why,
        RepoWhy::JoinableFailed
    );
    fake.reply("GET", REPOS, 401, json!({}));
    assert_eq!(
        why(list_team_vaults(&e, Some(TOKEN))).why,
        RepoWhy::SignedOut
    );
    let before = requests(&fake);
    assert_eq!(why(list_team_vaults(&e, None)).why, RepoWhy::Login);
    assert_eq!(requests(&fake), before, "no token, no request");
}

// ---- 초대 수락 ----

#[test]
fn an_invitation_is_accepted_with_patch() {
    let (fake, e) = fake();
    fake.reply("PATCH", "/user/repository_invitations/42", 204, Value::Null);
    accept_invitation(&e, Some(TOKEN), 42).unwrap();
    assert_eq!(
        fake.seen("PATCH", "/user/repository_invitations/42").len(),
        1
    );
}

#[test]
fn an_invitation_already_gone_counts_as_accepted() {
    // 수락했는데 받기가 실패해 다시 누른 경우 — 받기로 넘어가고, 정말 취소됐으면 받기가 찾지 못했다고 말한다
    let (fake, e) = fake();
    fake.reply("PATCH", "/user/repository_invitations/42", 404, json!({}));
    accept_invitation(&e, Some(TOKEN), 42).unwrap();
}

#[test]
fn accepting_fails_on_sign_out_bad_ids_and_errors() {
    let (fake, e) = fake();
    fake.reply("PATCH", "/user/repository_invitations/42", 401, json!({}));
    assert_eq!(
        why(accept_invitation(&e, Some(TOKEN), 42)).why,
        RepoWhy::SignedOut
    );
    fake.reply("PATCH", "/user/repository_invitations/42", 500, json!({}));
    assert_eq!(
        why(accept_invitation(&e, Some(TOKEN), 42)).why,
        RepoWhy::AcceptFailed { status: 500 }
    );
    let before = requests(&fake);
    for id in [0, 9_007_199_254_740_992] {
        assert_eq!(
            why(accept_invitation(&e, Some(TOKEN), id)).why,
            RepoWhy::UnknownInvite
        );
    }
    assert_eq!(requests(&fake), before, "bad ids are not sent");
}

// ---- 받기(clone) ----

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../src-tauri/resources/git")
        .join(host_target());
    let empty = std::env::temp_dir().join("doki-github-team-repo-empty.gitconfig");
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

/// 보관함 하나를 만들어 bare 로 올린다 — 팀 저장소 흉내
fn team_repo(git: &Git, root: &Path) -> PathBuf {
    let source = root.join("source");
    let bare = root.join("team.git");
    fs::create_dir_all(&source).unwrap();
    git.run(root, &["init", "-q", "--bare", "-b", "main", "team.git"])
        .unwrap();
    let skeleton = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../resources/vault-kit/projects/doki-app/vault-skeleton");
    doki_vault::create_vault(git, &source, &skeleton, None).expect("create vault");
    remote::set_remote(git, &source, &bare.to_string_lossy()).unwrap();
    remote::push_vault(git, &source).expect("push");
    bare
}

fn work_root() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let into = root.join("into");
    fs::create_dir_all(&into).unwrap();
    (tmp, root, into)
}

#[test]
fn a_team_repo_is_cloned_into_an_openable_vault() {
    let (_tmp, root, into) = work_root();
    let git = git();
    let bare = team_repo(&git, &root);
    let dir = clone_vault(&git, &bare.to_string_lossy(), &into).unwrap();
    assert_eq!(dir, into.join("team"));
    assert!(dir.join("wiki/INDEX.md").exists());
    // 받아 온 보관함은 팀 저장소를 origin 으로 갖는다 — 올리기가 바로 된다
    assert_eq!(
        git.run(&dir, &["remote", "get-url", "origin"])
            .unwrap()
            .trim(),
        bare.to_string_lossy()
    );
}

#[test]
fn a_missing_repo_is_a_retryable_not_found() {
    let (_tmp, root, into) = work_root();
    let url = root.join("nowhere.git").to_string_lossy().into_owned();
    assert_eq!(
        clone_vault(&git(), &url, &into),
        Err(CloneFailure::NotFound)
    );
    assert!(!into.join("nowhere").exists());
}

#[test]
fn a_failed_clone_into_a_folder_made_beforehand_keeps_the_folder() {
    let (_tmp, root, into) = work_root();
    fs::create_dir_all(into.join("nowhere")).unwrap();
    let url = root.join("nowhere.git").to_string_lossy().into_owned();
    assert_eq!(
        clone_vault(&git(), &url, &into),
        Err(CloneFailure::NotFound)
    );
    // 미리 만들어 둔 빈 폴더는 비우기만 하고 지우지 않는다
    assert!(into.join("nowhere").is_dir());
}

#[test]
fn an_existing_folder_with_files_is_left_alone() {
    let (_tmp, root, into) = work_root();
    let git = git();
    let bare = team_repo(&git, &root);
    fs::create_dir_all(into.join("team")).unwrap();
    fs::write(into.join("team/keep.txt"), "mine").unwrap();
    assert_eq!(
        clone_vault(&git, &bare.to_string_lossy(), &into),
        Err(CloneFailure::Exists {
            name: "team".into()
        })
    );
    assert_eq!(
        fs::read_to_string(into.join("team/keep.txt")).unwrap(),
        "mine"
    );
}

#[test]
fn a_repo_that_is_not_a_vault_leaves_no_folder_behind() {
    let (_tmp, root, into) = work_root();
    let git = git();
    let source = root.join("plain");
    fs::create_dir_all(&source).unwrap();
    git.run(&source, &["init", "-q", "-b", "main"]).unwrap();
    fs::write(source.join("readme.txt"), "not a vault").unwrap();
    git.run(&source, &["add", "-A"]).unwrap();
    git.run(
        &source,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "x",
        ],
    )
    .unwrap();
    git.run(&root, &["init", "-q", "--bare", "-b", "main", "plain.git"])
        .unwrap();
    let bare = root.join("plain.git").to_string_lossy().into_owned();
    git.spawn(
        &source,
        &["push", "-q", &bare, "main"],
        &SpawnOpts::default(),
    )
    .unwrap();
    let failure = clone_vault(&git, &bare, &into).unwrap_err();
    let CloneFailure::NotVault { missing } = failure else {
        panic!("expected not-vault, got {failure:?}");
    };
    assert!(!missing.is_empty());
    assert!(!into.join("plain").exists());
}

#[test]
fn an_empty_repo_is_cleaned_up_and_asks_to_retry() {
    let (_tmp, root, into) = work_root();
    let git = git();
    git.run(&root, &["init", "-q", "--bare", "-b", "main", "empty.git"])
        .unwrap();
    let url = root.join("empty.git").to_string_lossy().into_owned();
    assert_eq!(clone_vault(&git, &url, &into), Err(CloneFailure::Empty));
    assert!(!into.join("empty").exists());
}

#[test]
fn folder_names_come_from_the_url_and_dots_are_refused() {
    for (url, name) in [
        ("https://github.com/team/vault.git", Some("vault")),
        ("https://github.com/team/my-vault", Some("my-vault")),
        // 고른 폴더 자신·그 부모를 가리키는 이름은 폴더 이름이 아니다 — 실패 정리가 남의 폴더를 지운다
        ("https://github.com/team/..git", None),
        ("https://github.com/team/.git", None),
        ("https://github.com/team/va ult", None),
    ] {
        assert_eq!(repo_folder_name(url).as_deref(), name, "{url}");
    }
    let (_tmp, _root, into) = work_root();
    fs::write(into.join("keep.txt"), "mine").unwrap();
    assert_eq!(
        clone_vault(&git(), "https://github.com/team/..git", &into),
        Err(CloneFailure::BadUrl)
    );
    assert!(into.join("keep.txt").exists());
}

#[test]
fn clone_failures_say_what_to_do() {
    let exit = |stderr: &str| GitFailure {
        code: Some(128),
        stderr: stderr.into(),
        failure: FailureCause::Exit,
    };
    let other = |failure| GitFailure {
        code: None,
        stderr: String::new(),
        failure,
    };
    // 로그인하지 않아 띄우지 않은 받기는 로그인부터 · 로그인이 있는데 거절되면 다시 로그인
    assert_eq!(
        clone_failure(&other(FailureCause::Login)),
        CloneFailure::Login
    );
    assert_eq!(
        clone_failure(&other(FailureCause::Timeout)),
        CloneFailure::Timeout
    );
    for (stderr, expected) in [
        ("fatal: Authentication failed for x", CloneFailure::Auth),
        (
            "fatal: could not read Username for https://github.com: terminal prompts disabled",
            CloneFailure::Auth,
        ),
        (
            "remote: Repository not found.\nfatal: repository not found",
            CloneFailure::NotFound,
        ),
        (
            "fatal: unable to access: Could not resolve host: github.com",
            CloneFailure::Offline,
        ),
        ("remote: Permission denied", CloneFailure::NotFound),
        (
            "fatal: something odd\nfatal: last words",
            CloneFailure::Failed {
                detail: " — fatal: last words".into(),
            },
        ),
    ] {
        assert_eq!(clone_failure(&exit(stderr)), expected, "{stderr}");
    }
}
