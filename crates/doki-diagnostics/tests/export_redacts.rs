//! 진단 내보내기 — 기록에 찍힌 토큰·홈·보관함 경로가 묶음에 남지 않는다(Electron 판 redact.test.ts·bundle.test.ts 사례).
//! ui-hangul-ignore: 테스트 문구

use std::io::{Cursor, Read};
use std::time::{Duration, Instant};

use doki_diagnostics::log::Level;
use doki_diagnostics::{
    LogEntry, LogFile, Logger, MAX_LINE, RendererReport, ReportGate, build_zip, mcp_secret_values,
    normalize_report, pick_settings, read_logs, redact, remember_secrets,
};
use doki_settings::SettingsStore;
use serde_json::{Value, json};

const HOME: &str = "/Users/someone";
const TOKEN: &str = "ghp_bundleFakeToken0123456789abcdefgh";

fn unzip(bytes: &[u8]) -> Vec<(String, String)> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).expect("zip");
    let mut out = Vec::new();
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).expect("entry");
        let mut text = String::new();
        file.read_to_string(&mut text).expect("utf8");
        out.push((file.name().expect("name").into_owned(), text));
    }
    out.sort();
    out
}

fn entry(name: &str, text: &str) -> LogEntry {
    LogEntry {
        name: name.into(),
        bytes: text.as_bytes().to_vec(),
    }
}

fn only_main(zip: &[u8]) -> String {
    unzip(zip)
        .into_iter()
        .find(|(n, _)| n == "main.log")
        .expect("main.log")
        .1
}

#[test]
fn secrets_of_every_known_shape_are_masked() {
    let cases = [
        (
            "token ghp_abcdefghijklmnopqrstuvwxyz0123456789 end",
            "ghp_abcdefghij",
        ),
        (
            "github_pat_11ABCDEFG0123456789_abcdefXYZ",
            "github_pat_11ABC",
        ),
        (
            "authorization: Bearer gho_secretvalue123456789012345",
            "secretvalue",
        ),
        (
            "AUTHORIZATION: basic eC1hY2Nlc3MtdG9rZW46Z2hwXzEyMw==",
            "eC1hY2Nlc3M",
        ),
        ("https://x-access-token:s3cr3t@github.com/a/b.git", "s3cr3t"),
        ("key sk-ant-api03-AbC_dEf-123", "AbC_dEf"),
        (
            r#"claude --mcp-config {"mcpServers":{"a":{"env":{"K":"v1"}}}} -p"#,
            r#""v1""#,
        ),
        (r#"-c mcp_servers.search.env={API_KEY="abc123"}"#, "abc123"),
        (
            r#"{"data":"{\"access_token\":\"abcSECRET123\"}"}"#,
            "abcSECRET123",
        ),
        (
            "GET https://app.example/cb?code=oauthCode99&state=1",
            "oauthCode99",
        ),
        (
            "https://s3.example/x?X-Amz-Signature=sigValue77",
            "sigValue77",
        ),
        (
            r#"-c mcp_servers.search.args=["--api-key","k9k9k9"]"#,
            "k9k9k9",
        ),
        (
            r#"-c mcp_servers.web.url="https://h.example/s/tok777""#,
            "tok777",
        ),
        (
            "claude --mcp-config {\"a\":1\r\"env\":{\"K\":\"v2\"}}",
            r#""v2""#,
        ),
        ("GET https://api.example.com/x?api_key=zzz999&q=1", "zzz999"),
        (
            r#"--mcp-config {"a":{"args":["/Users/me/My Docs"],"env":{"NOTION_TOKEN":"ntn_SECRET1"}}}"#,
            "ntn_SECRET1",
        ),
        (
            r#"[ '-p', '--mcp-config', '{"a":{"env":{"K":"SECRET9"}}}' ]"#,
            "SECRET9",
        ),
        (
            r#"-c mcp_servers.n.env={"K"="pass word SECRET2"}"#,
            "SECRET2",
        ),
        ("{ OPENAI_API_KEY: 'sk-proj-abc', other: 1 }", "sk-proj-abc"),
        (r#"{"access_token":"opaque-value-1"}"#, "opaque-value-1"),
        ("used sk-proj-AAAAAAAAAAAAAAAAAAAAAAAA", "AAAAAAAAAAAAAAAA"),
        ("xoxb-123-456-abcdef", "abcdef"),
        (
            "remote https://oauth2:glpat-xyz123@gitlab.com/a.git",
            "xyz123",
        ),
    ];
    for (input, secret) in cases {
        let out = redact(input, None);
        assert!(!out.contains(secret), "{input} -> {out}");
        assert!(out.contains("[REDACTED]"), "{input} -> {out}");
    }
    assert_eq!(
        redact("{ e: 'AUTHORIZATION: basic eC1hY2Nlc3M=' }", None),
        "{ e: 'AUTHORIZATION: basic [REDACTED]' }"
    );
    assert_eq!(
        redact("sync failed: exit 128", None),
        "sync failed: exit 128"
    );
}

#[test]
fn known_values_home_and_windows_paths() {
    remember_secrets(["plain-known-secret", "x"]);
    assert_eq!(
        redact("weird form: plain-known-secret!", None),
        "weird form: [REDACTED]!"
    );
    assert_eq!(redact("x marks", None), "x marks");
    assert_eq!(
        redact("open /Users/kim/vault/a.md failed", Some("/Users/kim")),
        "open ~/vault/a.md failed"
    );
    assert_eq!(
        redact("/Users/kimberly/a", Some("/Users/kim")),
        "/Users/kimberly/a"
    );
    assert_eq!(
        redact(r"{ dir: 'C:\\Users\\kim\\vault' }", Some(r"C:\Users\kim")),
        r"{ dir: '~\\vault' }"
    );
    let home = r"C:\Users\Kim";
    assert_eq!(
        redact("git -C c:/users/kim/Documents/vault status", Some(home)),
        "git -C ~/Documents/vault status"
    );
    assert_eq!(
        redact(r"C:\Users\Kimberly\a", Some(home)),
        r"C:\Users\Kimberly\a"
    );
}

#[test]
fn secrets_glued_to_hangul_are_masked() {
    let token = "sk-ant-gluedHangulSecret0001";
    let line = format!("비밀번호token=hangulGlued42 키{token} 값ghp_ABCDEFGHIJKLMNOPQRSTUVWX12");
    let out = redact(&line, None);
    assert!(!out.contains("hangulGlued42"), "{out}");
    assert!(!out.contains(token), "{out}");
    assert!(!out.contains("ghp_ABCDEFGHIJ"), "{out}");
    assert!(out.starts_with("비밀번호token="), "{out}");
}

#[test]
fn a_known_secret_that_extends_another_is_masked_whole() {
    remember_secrets(["prefixKnown77", "prefixKnown77-tail-part"]);
    let out = redact("value prefixKnown77-tail-part end", None);
    assert_eq!(out, "value [REDACTED] end");
}

#[test]
fn long_lines_are_cut_without_leaving_a_known_secret_head() {
    let out = redact(&"a".repeat(MAX_LINE * 2), None);
    assert!(out.chars().count() <= MAX_LINE + 20);
    assert!(out.ends_with("…[truncated]"));
    let secret = format!("opaque{}", "Q7".repeat(300));
    remember_secrets([secret.clone()]);
    let line = format!(
        "{}{secret}{}",
        "x".repeat(MAX_LINE - 100),
        "y".repeat(MAX_LINE)
    );
    assert!(!redact(&line, None).contains(&secret[..40]));
}

#[test]
fn mcp_secrets_are_env_values_flagged_args_and_urls() {
    let servers = json!([
        {
            "env": { "API_KEY": "envsecret1" },
            "args": ["-y", "@modelcontextprotocol/server-filesystem", "--api-key", "argsecret1", "--token=inline1", "--stdio"],
            "url": ""
        },
        { "env": {}, "args": [], "url": "https://h.example/s/urlsecret1" },
        null,
        { "env": "oops", "args": "oops" }
    ]);
    assert_eq!(
        mcp_secret_values(Some(&servers)),
        ["envsecret1", "argsecret1", "https://h.example/s/urlsecret1"]
    );
    assert!(mcp_secret_values(Some(&json!("not a list"))).is_empty());
}

fn settings_with(value: Value) -> doki_settings::Settings {
    let dir = tempfile::tempdir().expect("tmp");
    std::fs::write(dir.path().join("settings.json"), value.to_string()).expect("write");
    SettingsStore::new(dir.path()).load()
}

#[test]
fn settings_keep_only_the_allow_list() {
    let settings = settings_with(json!({
        "claudePath": format!("{HOME}/.local/bin/claude"),
        "vaultDir": format!("{HOME}/Documents/내 보관함"),
        "recentVaultDirs": [format!("{HOME}/Documents/다른 보관함")],
        "theme": "dark",
        "language": "en",
        "engine": "codex",
        "model": "gpt-5",
        "draftModel": "gpt-5-mini",
        "uiPrefs": { "showFileExtensions": true, "showChatMeters": false },
        "chatDefaults": { "permissionMode": "edits", "userSettings": false, "note": TOKEN },
        "mcpServers": [{
            "name": "notion", "enabled": true, "kind": "stdio",
            "command": format!("{HOME}/bin/notion-mcp"),
            "args": ["--token", TOKEN], "env": { "NOTION_TOKEN": TOKEN }, "url": ""
        }, null, "x"],
        "githubUser": { "login": "gh-someone", "id": 1 },
        "onboardingRepo": "someone/brain",
        "onboardingPurpose": "내 비밀 계획"
    }));
    let picked = pick_settings(&settings, Some(HOME));
    assert_eq!(picked["claudePath"], "~/.local/bin/claude");
    assert_eq!(picked["hasVault"], true);
    assert_eq!(picked["recentVaultCount"], 1);
    assert_eq!(picked["theme"], "dark");
    assert_eq!(picked["language"], "en");
    assert_eq!(picked["model"], "gpt-5");
    assert_eq!(
        picked["chatDefaults"],
        json!({ "permissionMode": "edits", "userSettings": false })
    );
    assert_eq!(
        picked["mcpServers"],
        json!([{ "name": "notion", "kind": "stdio", "enabled": true }])
    );
    let text = picked.to_string();
    for secret in [
        TOKEN,
        "내 보관함",
        "다른 보관함",
        "someone/brain",
        "내 비밀 계획",
        "gh-someone",
        "notion-mcp",
        HOME,
    ] {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
    let odd = pick_settings(
        &settings_with(json!({ "model": { "secret": TOKEN }, "language": TOKEN })),
        Some(HOME),
    );
    assert!(!odd.to_string().contains(TOKEN));
    assert!(odd.get("model").is_none());
    assert_eq!(odd["language"], "ko");
    assert_eq!(
        pick_settings(&settings_with(json!({})), Some(HOME)),
        json!({ "hasVault": false, "recentVaultCount": 0 })
    );
}

#[test]
fn the_zip_holds_logs_and_info_masked_again_with_vault_paths_replaced() {
    let zip = build_zip(
        &[
            entry("main.log", &format!("line one\nBearer {TOKEN}\n{HOME}/x")),
            entry("main.1.log", "older"),
        ],
        &json!({ "app": { "version": "1.2.3" }, "note": format!("token {TOKEN}") }),
        Some(HOME),
        &[],
    )
    .expect("zip");
    let files = unzip(&zip);
    let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["diagnostics.json", "main.1.log", "main.log"]);
    assert_eq!(files[2].1, "line one\nBearer [REDACTED]\n~/x");
    assert_eq!(files[1].1, "older");
    let info: Value = serde_json::from_str(&files[0].1).expect("json");
    assert_eq!(info["app"]["version"], "1.2.3");
    assert!(!files[0].1.contains(TOKEN));

    let vault = format!("{HOME}/Documents/내 보관함");
    let zip = build_zip(
        &[entry(
            "main.log",
            &format!("open ~/Documents/내 보관함/회사.md failed\nraw {vault}/a.md"),
        )],
        &json!({}),
        Some(HOME),
        &[vault],
    )
    .expect("zip");
    assert_eq!(
        only_main(&zip),
        "open <vault>/회사.md failed\nraw <vault>/a.md"
    );

    let zip = build_zip(
        &[entry(
            "main.log",
            "{ dir: 'C:\\\\Users\\\\Kim\\\\Documents\\\\Brain' }\ngit -C c:/users/kim/documents/brain status",
        )],
        &json!({}),
        Some(r"C:\Users\Kim"),
        &[r"C:\Users\Kim\Documents\Brain".to_string()],
    )
    .expect("zip");
    assert_eq!(only_main(&zip), "{ dir: '<vault>' }\ngit -C <vault> status");

    let zip = build_zip(
        &[entry("main.log", &format!("progress\rBearer {TOKEN}"))],
        &json!({}),
        None,
        &[],
    )
    .expect("zip");
    assert_eq!(only_main(&zip), "progress\nBearer [REDACTED]");

    let mut lines: Vec<String> = (0..200)
        .map(|n| format!("line {n} {}", "x".repeat(100)))
        .collect();
    lines.push(format!("last Bearer {TOKEN}"));
    let zip = build_zip(
        &[entry("main.log", &lines.join("\n"))],
        &json!({}),
        None,
        &[],
    )
    .expect("zip");
    let main = only_main(&zip);
    assert_eq!(main.split('\n').count(), 201);
    assert!(main.ends_with("last Bearer [REDACTED]"));
}

#[test]
fn what_the_app_logged_leaves_only_masked_lines_after_rotation() {
    let dir = tempfile::tempdir().expect("tmp");
    let home = dir.path().join("home");
    let home_text = home.to_string_lossy().into_owned();
    let vault = home.join("Documents").join("Brain");
    let vault_text = vault.to_string_lossy().into_owned();
    // 작은 상한 — 몇 줄 만에 회전한다
    let logger = Logger::new(
        LogFile::new(dir.path().join("logs"), "main", 400, 2),
        Some(home_text.clone()),
    );
    logger.debug("main", "hidden until developer mode");
    logger.info("main", &format!("opened {vault_text}/회사 계획.md"));
    logger.warn(
        "sync",
        &format!("push failed: Authorization: Bearer {TOKEN}"),
    );
    for n in 0..20 {
        logger.info("chat", &format!("turn {n} wrote {vault_text}/notes/{n}.md"));
    }
    logger.set_level(Level::Debug);
    logger.debug("main", "now visible");
    let report = normalize_report(&RendererReport {
        level: Some("warn".into()),
        message: Some(format!("render failed\nat {vault_text}/a.md token={TOKEN}")),
        stack: Some(format!("Error: x\n    at {home_text}/app.js:1")),
    });
    assert_eq!(report.level, Level::Warn);
    assert!(!report.message.contains('\n'));
    logger.log(
        report.level,
        "renderer",
        &format!(
            "{} {}",
            report.message,
            report.stack.clone().unwrap_or_default()
        ),
    );

    let (logs, unreadable) = read_logs(&logger.file().files());
    assert!(unreadable.is_empty());
    let names: Vec<&str> = logs.iter().map(|l| l.name.as_str()).collect();
    assert!(
        names.contains(&"main.log") && names.contains(&"main.1.log"),
        "{names:?}"
    );
    assert!(!names.contains(&"main.3.log"), "keep 2: {names:?}");
    let raw: String = logs
        .iter()
        .map(|l| String::from_utf8_lossy(&l.bytes))
        .collect();
    assert!(!raw.contains(TOKEN), "masked when written");
    assert!(!raw.contains(&home_text), "home shortened when written");
    assert!(!raw.contains("hidden until developer mode"));
    assert!(raw.contains("now visible"));

    let zip = build_zip(
        &logs,
        &json!({ "logs": logs.iter().map(|l| l.name.clone()).collect::<Vec<_>>() }),
        Some(&home_text),
        std::slice::from_ref(&vault_text),
    )
    .expect("zip");
    let files = unzip(&zip);
    for (name, text) in &files {
        assert!(
            name == "diagnostics.json" || name.starts_with("main."),
            "only logs and info: {name}"
        );
        for leaked in [
            TOKEN,
            home_text.as_str(),
            vault_text.as_str(),
            "Documents/Brain",
        ] {
            assert!(!text.contains(leaked), "{leaked} in {name}: {text}");
        }
    }
    let all: String = files.iter().map(|(_, t)| t.as_str()).collect();
    assert!(all.contains("wrote <vault>/notes/19.md"), "{all}");
    assert!(all.contains("at <vault>/a.md token=[REDACTED]"), "{all}");
    assert!(all.contains("[renderer]"));
}

#[test]
fn a_report_storm_is_cut_and_counted_once() {
    let start = Instant::now();
    let mut gate = ReportGate::new(3, Duration::from_secs(10), start);
    let taken = (0..5).filter(|_| gate.take(start).take).count();
    assert_eq!(taken, 3);
    let next = gate.take(start + Duration::from_secs(11));
    assert!(next.take);
    assert_eq!(next.suppressed, Some(2));
    assert_eq!(gate.take(start + Duration::from_secs(12)).suppressed, None);
    let bare = normalize_report(&RendererReport::default());
    assert_eq!(bare.level, Level::Error);
    assert_eq!(bare.message, "(no message)");
}
