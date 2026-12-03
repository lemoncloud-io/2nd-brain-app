//! PR 리뷰 보기(AC-28) — 가짜 GitHub 의 PR 을 앱 로그인 토큰으로 읽어 바뀐 파일·hunk 를 돌려주는가.
//! 토큰이 없으면 요청 없이 need-login(무한 로딩 없음), 큰 PR 은 상한에서 자르고, 파일 경로는 글로만 돌려준다.
//! ui-hangul-ignore: 테스트

#[path = "support/fake_github.rs"]
mod fake_github;

use std::time::{Duration, Instant};

use doki_github::review::{FILE_LINES_MAX, FILES_MAX, LINE_CHARS_MAX, TOTAL_LINES_MAX};
use doki_github::{
    Endpoints, FileStatus, GithubFailure, LineKind, PatchState, Repo, list_pulls, pull_files,
};
use fake_github::FakeGithub;
use serde_json::{Value, json};

const TOKEN: &str = "gho_review_token";

fn repo() -> Repo {
    Repo {
        owner: "team".into(),
        repo: "vault".into(),
    }
}

fn meta(number: u64, changed: u64) -> Value {
    json!({
        "number": number,
        "title": "Add the meeting notes",
        "user": { "login": "mina" },
        "head": { "ref": "app/edits-1" },
        "base": { "ref": "main" },
        "html_url": format!("https://github.com/team/vault/pull/{number}"),
        "updated_at": "2026-11-30T10:00:00Z",
        "draft": false,
        "changed_files": changed
    })
}

fn file(name: &str, status: &str, patch: Option<&str>) -> Value {
    let mut f = json!({ "filename": name, "status": status, "additions": 2, "deletions": 1 });
    if let Some(p) = patch {
        f["patch"] = json!(p);
    }
    f
}

fn fake() -> (FakeGithub, Endpoints) {
    let fake = FakeGithub::start(TOKEN);
    let endpoints = Endpoints::new(&fake.base, &fake.base);
    (fake, endpoints)
}

#[test]
fn the_app_token_reads_open_pulls_and_their_changed_lines() {
    let (fake, endpoints) = fake();
    fake.add_review(
        meta(7, 4),
        vec![
            file(
                "wiki/meeting.md",
                "modified",
                Some("@@ -1,2 +1,3 @@\n # Meeting\n-old line\n+new line\n+second\n"),
            ),
            file("wiki/new.md", "renamed", Some("@@ -0,0 +1 @@\n+hello")),
            file("raw/scan.pdf", "added", None),
            file(
                "../../.ssh/id_rsa",
                "removed",
                Some("@@ -1 +0,0 @@\n-SECRET-IN-PR"),
            ),
        ],
    );
    let pulls = list_pulls(&endpoints, Some(TOKEN), &repo()).unwrap();
    assert_eq!(pulls.len(), 1);
    assert_eq!(pulls[0].number, 7);
    assert_eq!(pulls[0].author, "mina");
    assert_eq!(pulls[0].head, "app/edits-1");

    let got = pull_files(&endpoints, Some(TOKEN), &repo(), 7).unwrap();
    assert_eq!(got.pull.title, "Add the meeting notes");
    assert_eq!(got.changed_files, 4);
    assert!(!got.truncated);
    let md = &got.files[0];
    assert_eq!(md.path, "wiki/meeting.md");
    assert_eq!(md.status, FileStatus::Modified);
    assert_eq!(md.patch, PatchState::Shown);
    let kinds: Vec<(LineKind, &str)> = md.hunks[0]
        .lines
        .iter()
        .map(|l| (l.kind, l.text.as_str()))
        .collect();
    assert_eq!(
        kinds,
        vec![
            (LineKind::Context, "# Meeting"),
            (LineKind::Del, "old line"),
            (LineKind::Add, "new line"),
            (LineKind::Add, "second"),
        ]
    );
    assert_eq!(got.files[1].status, FileStatus::Renamed);
    assert_eq!(
        got.files[2].patch,
        PatchState::TooLarge,
        "GitHub gave no lines"
    );
    // 파일 경로는 글 그대로 — 로컬 파일로 풀지 않는다
    assert_eq!(got.files[3].path, "../../.ssh/id_rsa");
    assert_eq!(got.files[3].hunks[0].lines[0].text, "SECRET-IN-PR");

    // 모든 요청이 앱 토큰을 실었다
    let seen = fake.state.lock().unwrap().seen.clone();
    assert!(seen.len() >= 3);
    for s in &seen {
        assert_eq!(
            s.auth.as_deref(),
            Some(format!("Bearer {TOKEN}").as_str()),
            "{}",
            s.path
        );
    }
}

#[test]
fn without_a_token_nothing_is_sent_and_the_answer_comes_at_once() {
    let (fake, endpoints) = fake();
    fake.add_review(meta(7, 0), vec![]);
    let at = Instant::now();
    assert_eq!(
        list_pulls(&endpoints, None, &repo()),
        Err(GithubFailure::NeedLogin)
    );
    assert_eq!(
        pull_files(&endpoints, None, &repo(), 7).unwrap_err(),
        GithubFailure::NeedLogin
    );
    assert!(at.elapsed() < Duration::from_secs(1));
    assert!(fake.state.lock().unwrap().seen.is_empty());
    // 다른 토큰(만료)은 GitHub 이 401 — 끝없이 기다리지 않고 다시 로그인으로("보낼 권한 없음" 이 아니다)
    assert_eq!(
        list_pulls(&endpoints, Some("gho_stale"), &repo()),
        Err(GithubFailure::NeedLogin)
    );
    // 없는 PR·닿지 않는 GitHub
    assert_eq!(
        pull_files(&endpoints, Some(TOKEN), &repo(), 99).unwrap_err(),
        GithubFailure::RepoNotFound
    );
    let dead = Endpoints::new("http://127.0.0.1:9", "http://127.0.0.1:9");
    assert_eq!(
        list_pulls(&dead, Some(TOKEN), &repo()),
        Err(GithubFailure::Offline)
    );
    // 주소 경로를 바꾸는 저장소 이름은 보내지 않는다
    let before = fake.state.lock().unwrap().seen.len();
    let dotted = Repo {
        owner: "team".into(),
        repo: "..".into(),
    };
    assert_eq!(
        list_pulls(&endpoints, Some(TOKEN), &dotted),
        Err(GithubFailure::NotGithubRepo)
    );
    assert_eq!(fake.state.lock().unwrap().seen.len(), before);
}

#[test]
fn big_pulls_are_cut_at_the_limits() {
    let (fake, endpoints) = fake();
    // 350 파일 — 3쪽(300)까지만
    let many: Vec<Value> = (0..350)
        .map(|i| {
            file(
                &format!("wiki/p{i}.md"),
                "modified",
                Some("@@ -1 +1 @@\n-a\n+b"),
            )
        })
        .collect();
    fake.add_review(meta(1, 350), many);
    let got = pull_files(&endpoints, Some(TOKEN), &repo(), 1).unwrap();
    assert_eq!(got.files.len(), FILES_MAX);
    assert!(got.truncated);
    assert_eq!(
        fake.seen("GET", "/repos/team/vault/pulls/1/files?per_page=100&page=4")
            .len(),
        0
    );

    // 한 파일 3만 줄 + 아주 긴 줄 — 파일마다 1500줄, 모두 20000줄, 한 줄 2000자
    let long = "x".repeat(LINE_CHARS_MAX * 5);
    let mut huge = String::from("@@ -0,0 +1,30000 @@\n");
    huge.push_str(&format!("+{long}\n"));
    for i in 0..30_000 {
        huge.push_str(&format!("+line {i}\n"));
    }
    let files: Vec<Value> = (0..20)
        .map(|i| file(&format!("big{i}.md"), "added", Some(&huge)))
        .collect();
    fake.add_review(meta(2, 20), files);
    let got = pull_files(&endpoints, Some(TOKEN), &repo(), 2).unwrap();
    assert!(got.truncated);
    let total: usize = got
        .files
        .iter()
        .flat_map(|f| &f.hunks)
        .map(|h| h.lines.len())
        .sum();
    assert!(total <= TOTAL_LINES_MAX, "{total}");
    for f in &got.files {
        let lines: usize = f.hunks.iter().map(|h| h.lines.len()).sum();
        assert!(lines <= FILE_LINES_MAX);
        if lines > 0 {
            assert_eq!(f.patch, PatchState::Cut);
        }
    }
    let first = &got.files[0].hunks[0].lines[0].text;
    assert_eq!(
        first.chars().count(),
        LINE_CHARS_MAX + 1,
        "cut with an ellipsis"
    );
}
