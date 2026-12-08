//! 후보 경로(OS 별 규칙)와 계정 사용량 읽기 — 가짜 자격증명·엔드포인트로(Electron 판 `claude-cli.test.ts` cliCandidates·
//! `usage-service.test.ts`). ui-hangul-ignore: 테스트 주석

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use doki_cli::resolve::{Env, cli_candidates};
use doki_cli::usage::{
    AccountUsage, ScopedUsage, Token, UsageReader, UsageSource, parse_usage, token_in,
};
use serde_json::{Value, json};

fn env(pairs: &[(&str, &str)]) -> Env {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

#[test]
fn windows_reads_semicolon_path_with_pathext_and_the_official_and_npm_places() {
    let e = env(&[
        ("Path", "C:\\Tools;C:\\nodejs"),
        ("PATHEXT", ".EXE;.CMD"),
        ("USERPROFILE", "C:\\Users\\kim"),
        ("APPDATA", "C:\\Users\\kim\\AppData\\Roaming"),
    ]);
    assert_eq!(
        cli_candidates("claude", None, &e, true),
        [
            "C:\\Tools\\claude.exe",
            "C:\\Tools\\claude.cmd",
            "C:\\nodejs\\claude.exe",
            "C:\\nodejs\\claude.cmd",
            "C:\\Users\\kim\\.local\\bin\\claude.exe",
            "C:\\Users\\kim\\AppData\\Roaming\\npm\\claude.cmd"
        ]
    );
}

#[test]
fn windows_codex_also_looks_where_its_install_script_puts_it_and_claude_does_not() {
    let e = env(&[
        ("Path", "C:\\Tools"),
        ("PATHEXT", ".EXE"),
        ("USERPROFILE", "C:\\Users\\kim"),
        ("LOCALAPPDATA", "C:\\Users\\kim\\AppData\\Local"),
    ]);
    assert_eq!(
        cli_candidates("codex", None, &e, true),
        [
            "C:\\Tools\\codex.exe",
            "C:\\Users\\kim\\.local\\bin\\codex.exe",
            "C:\\Users\\kim\\AppData\\Local\\Programs\\OpenAI\\Codex\\bin\\codex.exe"
        ]
    );
    let only_local = env(&[("Path", ""), ("PATHEXT", ".EXE"), ("LOCALAPPDATA", "C:\\x")]);
    assert!(cli_candidates("claude", None, &only_local, true).is_empty());
}

#[test]
fn unix_reads_colon_path_and_the_places_the_dock_cannot_see() {
    let e = env(&[("PATH", "/usr/bin:/bin"), ("HOME", "/Users/kim")]);
    assert_eq!(
        cli_candidates("codex", Some("/custom/codex"), &e, false),
        [
            "/custom/codex",
            "/usr/bin/codex",
            "/bin/codex",
            "/Users/kim/.local/bin/codex",
            "/opt/homebrew/bin/codex",
            "/usr/local/bin/codex"
        ]
    );
}

#[test]
fn unix_npm_clis_also_look_in_bun_npm_global_and_the_opencode_installer_folder() {
    let e = env(&[("PATH", "/usr/bin"), ("HOME", "/Users/kim")]);
    assert_eq!(
        cli_candidates("opencode", None, &e, false),
        [
            "/usr/bin/opencode",
            "/Users/kim/.local/bin/opencode",
            "/opt/homebrew/bin/opencode",
            "/usr/local/bin/opencode",
            "/Users/kim/.opencode/bin/opencode",
            "/Users/kim/.bun/bin/opencode",
            "/Users/kim/.npm-global/bin/opencode"
        ]
    );
    assert_eq!(
        cli_candidates("pi", None, &e, false),
        [
            "/usr/bin/pi",
            "/Users/kim/.local/bin/pi",
            "/opt/homebrew/bin/pi",
            "/usr/local/bin/pi",
            "/Users/kim/.bun/bin/pi",
            "/Users/kim/.npm-global/bin/pi"
        ]
    );
}

fn body() -> Value {
    json!({
        "five_hour": {"utilization": 42.4, "resets_at": "2026-09-21T15:00:00Z"},
        "seven_day": {"utilization": 69, "resets_at": "2026-09-24T00:00:00Z"},
        "limits": [
            {"kind": "weekly_scoped", "percent": 31.7, "scope": {"model": {"display_name": "Opus"}}},
            {"kind": "weekly", "percent": 12},
            {"kind": "weekly_scoped", "percent": "many", "scope": {"model": {"display_name": "Sonnet"}}}
        ]
    })
}

#[test]
fn both_windows_resets_and_per_model_limits_are_read_and_odd_shapes_do_not_throw() {
    assert_eq!(
        parse_usage(&body()),
        AccountUsage {
            five_hour: Some(42),
            seven_day: Some(69),
            five_hour_resets_at: Some("2026-09-21T15:00:00Z".into()),
            seven_day_resets_at: Some("2026-09-24T00:00:00Z".into()),
            scoped: vec![ScopedUsage {
                name: "Opus".into(),
                percent: 32
            }]
        }
    );
    for odd in [
        json!(null),
        json!([1]),
        json!({"five_hour": 3, "limits": {}}),
    ] {
        assert_eq!(parse_usage(&odd), AccountUsage::default());
    }
    assert!(token_in("{\"claudeAiOauth\":{\"accessToken\":\"\"}}").is_none());
    assert!(token_in("not json").is_none());
}

/// 가짜 — 응답 차례를 정해 두고 몇 번 불렸는지 센다
struct Fake {
    token: Option<&'static str>,
    answers: Mutex<Vec<Result<(u16, Value), String>>>,
    asked: AtomicUsize,
    read_delay: Duration,
}

impl Fake {
    fn new(token: Option<&'static str>, answers: Vec<Result<(u16, Value), String>>) -> Arc<Self> {
        Arc::new(Self {
            token,
            answers: Mutex::new(answers),
            asked: AtomicUsize::new(0),
            read_delay: Duration::ZERO,
        })
    }
}

impl UsageSource for Fake {
    fn read_token(&self) -> Option<Token> {
        std::thread::sleep(self.read_delay);
        self.token.map(|t| Token::new(t.to_string()))
    }

    fn ask(&self, _token: &Token) -> Result<(u16, Value), String> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let mut answers = self.answers.lock().unwrap();
        if answers.len() > 1 {
            answers.remove(0)
        } else {
            answers[0].clone()
        }
    }
}

#[tokio::test]
async fn within_the_cache_it_does_not_ask_again_unless_fresh() {
    let fake = Fake::new(Some("tok"), vec![Ok((200, body()))]);
    let read = UsageReader::new(fake.clone());
    assert_eq!(read.read(false).await.five_hour, Some(42));
    read.read(false).await;
    assert_eq!(fake.asked.load(Ordering::SeqCst), 1);
    read.read(true).await;
    assert_eq!(fake.asked.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn overlapping_reads_become_one_request() {
    let fake = Arc::new(Fake {
        token: Some("tok"),
        answers: Mutex::new(vec![Ok((200, body()))]),
        asked: AtomicUsize::new(0),
        read_delay: Duration::from_millis(100),
    });
    let read = UsageReader::new(fake.clone());
    let (a, b, c) = tokio::join!(read.read(false), read.read(false), read.read(true));
    assert_eq!(a, b);
    assert_eq!(b, c);
    assert_eq!(fake.asked.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_rotated_token_is_read_once_more_and_a_second_success_is_used() {
    let fake = Fake::new(Some("tok"), vec![Ok((401, Value::Null))]);
    let read = UsageReader::new(fake.clone());
    assert_eq!(read.read(false).await, AccountUsage::default());
    assert_eq!(fake.asked.load(Ordering::SeqCst), 2);

    let fake = Fake::new(Some("tok"), vec![Ok((403, Value::Null)), Ok((200, body()))]);
    assert_eq!(UsageReader::new(fake).read(false).await.seven_day, Some(69));
}

#[tokio::test]
async fn no_token_a_dead_network_and_failures_are_quietly_empty_and_remembered() {
    let fake = Fake::new(None, vec![Ok((200, body()))]);
    assert_eq!(
        UsageReader::new(fake.clone()).read(false).await,
        AccountUsage::default()
    );
    assert_eq!(fake.asked.load(Ordering::SeqCst), 0);

    let fake = Fake::new(Some("tok"), vec![Err("offline".into())]);
    let read = UsageReader::new(fake.clone());
    assert_eq!(read.read(false).await, AccountUsage::default());
    // 실패도 캐시 시간 동안 기억한다
    read.read(false).await;
    assert_eq!(fake.asked.load(Ordering::SeqCst), 1);

    let fake = Fake::new(Some("tok"), vec![Ok((500, Value::Null))]);
    assert_eq!(
        UsageReader::new(fake).read(false).await,
        AccountUsage::default()
    );
}

#[tokio::test]
async fn over_the_time_budget_it_does_not_retry() {
    let fake = Arc::new(Fake {
        token: Some("tok"),
        answers: Mutex::new(vec![Ok((401, Value::Null))]),
        asked: AtomicUsize::new(0),
        read_delay: Duration::from_millis(60),
    });
    let read = UsageReader::with_times(
        fake.clone(),
        Duration::from_secs(60),
        Duration::from_millis(30),
    );
    assert_eq!(read.read(false).await, AccountUsage::default());
    assert_eq!(fake.asked.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn the_token_appears_nowhere_in_what_comes_back() {
    let fake = Fake::new(Some("sk-secret-42"), vec![Ok((200, body()))]);
    let usage = UsageReader::new(fake).read(false).await;
    assert!(
        !serde_json::to_string(&usage)
            .unwrap()
            .contains("sk-secret-42")
    );
    assert!(!format!("{usage:?}").contains("sk-secret-42"));
    assert_eq!(
        format!("{:?}", Token::new("sk-secret-42".into())),
        "Token(..)"
    );
}
