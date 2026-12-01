//! s04 첫 실행 — 템플릿으로 내 비공개 저장소 만들기(Electron 판 `repos.ts` generateFromTemplate). 이름이 겹치면 다음 번호,
//! 템플릿이 안 보이면(404) 뼈대 길로 넘길 표시, 그 밖은 실패 종류. 가짜 GitHub 이 받은 본문으로 단언한다. ui-hangul-ignore: 테스트
#![cfg(unix)]

#[path = "support/fake_github.rs"]
mod fake_github;

use doki_github::repos::{
    Generated, RepoWhy, STARTER_NAME_TRIES, generate_from_template, starter_repo_name,
};
use doki_github::{Endpoints, VAULT_TEMPLATE};
use fake_github::FakeGithub;
use serde_json::{Value, json};

const TOKEN: &str = "gho_generate";
const GENERATE: &str = "/repos/lemoncloud-io/doki/generate";

fn fake() -> (FakeGithub, Endpoints) {
    let fake = FakeGithub::start(TOKEN);
    let endpoints = Endpoints::new(&fake.base, &fake.base);
    (fake, endpoints)
}

fn names(fake: &FakeGithub) -> Vec<String> {
    fake.seen("POST", GENERATE)
        .iter()
        .map(|s| {
            let body: Value = serde_json::from_str(&s.body).unwrap();
            assert_eq!(body["private"], true, "never a public repo");
            body["name"].as_str().unwrap().to_string()
        })
        .collect()
}

#[test]
fn the_template_makes_a_private_doki_repo_under_my_account() {
    let (fake, e) = fake();
    let made = generate_from_template(&e, Some(TOKEN), VAULT_TEMPLATE, "mina").unwrap();
    assert_eq!(made, Generated::Repo("mina/doki".into()));
    let body: Value = serde_json::from_str(&fake.seen("POST", GENERATE)[0].body).unwrap();
    assert_eq!(body["owner"], "mina");
    assert_eq!(body["include_all_branches"], false);
}

#[test]
fn every_name_taken_stops_after_the_last_try() {
    let (fake, e) = fake();
    {
        let mut state = fake.state.lock().unwrap();
        for n in 1..=STARTER_NAME_TRIES {
            state.owned.insert(format!("mina/{}", starter_repo_name(n)));
        }
    }
    let failure = generate_from_template(&e, Some(TOKEN), VAULT_TEMPLATE, "mina").unwrap_err();
    assert_eq!(
        failure.why,
        RepoWhy::StarterTaken {
            name: "doki".into(),
            tries: 10
        }
    );
    assert_eq!(names(&fake).len(), 10);
    assert_eq!(names(&fake)[9], "doki-10");
}

#[test]
fn a_hidden_template_is_reported_for_the_skeleton_path() {
    let (fake, e) = fake();
    fake.reply("POST", GENERATE, 404, json!({ "message": "Not Found" }));
    assert_eq!(
        generate_from_template(&e, Some(TOKEN), VAULT_TEMPLATE, "mina").unwrap(),
        Generated::TemplateHidden(Some("Not Found".into()))
    );
}

#[test]
fn other_replies_become_failure_kinds_with_what_github_said() {
    let (fake, e) = fake();
    fake.reply(
        "POST",
        GENERATE,
        401,
        json!({ "message": "Bad credentials" }),
    );
    let failure = generate_from_template(&e, Some(TOKEN), VAULT_TEMPLATE, "mina").unwrap_err();
    assert_eq!(failure.why, RepoWhy::SignedOut);
    fake.reply("POST", GENERATE, 500, json!({ "message": "boom" }));
    let failure = generate_from_template(&e, Some(TOKEN), VAULT_TEMPLATE, "mina").unwrap_err();
    assert_eq!(failure.why, RepoWhy::StarterFailed { status: 500 });
    assert_eq!(failure.detail.as_deref(), Some("boom"));
    // 만들어졌는데 이름을 못 읽으면 보낸 이름으로 이어 간다 — 실패로 돌리면 다시 누를 때 하나 더 생긴다
    fake.reply("POST", GENERATE, 201, json!({}));
    assert_eq!(
        generate_from_template(&e, Some(TOKEN), VAULT_TEMPLATE, "mina").unwrap(),
        Generated::Repo("mina/doki".into())
    );
}

#[test]
fn a_bad_owner_or_template_sends_nothing() {
    let (fake, e) = fake();
    for (template, owner) in [("lemoncloud-io/doki", "a/b"), ("no-slash", "mina")] {
        let failure = generate_from_template(&e, Some(TOKEN), template, owner).unwrap_err();
        assert_eq!(failure.why, RepoWhy::NoOwner);
    }
    assert!(fake.state.lock().unwrap().seen.is_empty());
}
