//! Doki 브랜드 검사(플랜 s26) — 앱 이름·번들 ID·저장 자리, 그리고 볼트·화면에 남는 글에 옛 이름(2nd-brain)이 없는지.
//! ui-hangul-ignore: 개발자 주석

use std::fs;
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

#[test]
fn the_app_is_doki_and_keeps_its_data_under_the_doki_bundle_id() {
    let text = fs::read_to_string(repo().join("src-tauri/tauri.conf.json")).expect("conf");
    let conf: serde_json::Value = serde_json::from_str(&text).expect("json");
    assert_eq!(conf["productName"], "Doki");
    // 설정·진단 기록은 app_data_dir(이 identifier 아래), 웹 탭 저장소도 이 값에서 온다
    assert_eq!(conf["identifier"], "io.lemoncloud.doki");
    let lib = fs::read_to_string(repo().join("src-tauri/src/lib.rs")).expect("lib.rs");
    assert!(
        lib.contains("app.path().app_data_dir()"),
        "settings live under the bundle id"
    );
    // GitHub 로그인 토큰의 키체인 항목 이름
    assert!(
        lib.contains(r#"KeychainStore::new("doki")"#),
        "keychain service is doki"
    );
}

#[test]
fn app_commits_are_doki_and_commits_from_the_old_name_still_count_as_the_app() {
    assert_eq!(doki_git::APP_NAME, "Doki");
    assert!(doki_git::is_app_author("Doki", doki_git::APP_EMAIL));
    // 이미 쓰던 보관함: 옛 커밋과, 옛 값이 남은 보관함 git 설정으로 AI 가 만든 커밋
    assert!(doki_git::is_app_author(
        "2nd-brain",
        "vault@2nd-brain.local"
    ));
    assert!(doki_git::is_app_author(
        "2nd-brain Desktop",
        "vault@2nd-brain.local"
    ));
    assert!(!doki_git::is_app_author("Doki", "someone@example.com"));
    assert!(!doki_git::is_app_author("alice", doki_git::APP_EMAIL));
}

/// 화면·볼트 글이 아니라 저장 자리 이름이라 남기는 것 — 바꾸면 이미 쓰던 보관함의 공유 기록·패널 상태를 잃는다
const KEPT_INTERNAL: &[&str] = &[
    "\"2nd-brain-edit-share.json\"",
    "\"2nd-brain-team-reviews.json\"",
    "'2nd-brain:left-collapsed'",
    "'2nd-brain:engine-settings-changed'",
];

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            files(&path, out);
        } else {
            out.push(path);
        }
    }
}

#[test]
fn nothing_the_user_or_the_vault_sees_still_says_2nd_brain() {
    let root = repo();
    let mut all = Vec::new();
    for dir in [
        "src/shared/i18n",
        "resources/vault-kit/projects/doki-app/vault-skeleton",
        "resources/vault-kit/projects/second-brain/config/skills",
        "src-tauri/src",
    ] {
        files(&root.join(dir), &mut all);
    }
    for entry in fs::read_dir(root.join("crates")).expect("crates") {
        let src = entry.expect("crate").path().join("src");
        if src.is_dir() {
            files(&src, &mut all);
        }
    }
    all.push(root.join("src/renderer/index.html"));
    let mut renderer = Vec::new();
    files(&root.join("src/renderer/src"), &mut renderer);
    all.extend(renderer.into_iter().filter(|p| {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        !name.contains(".test.")
    }));
    let mut left = Vec::new();
    for path in &all {
        let Ok(text) = fs::read_to_string(path) else {
            continue;
        };
        for (n, line) in text.lines().enumerate() {
            let t = line.trim_start();
            // Rust 문서 주석(///·//!)과 옛 이름 목록 정의 줄만 통째로 남긴다
            if t.starts_with("///") || t.starts_with("//!") || t.starts_with("pub const PAST_APP_")
            {
                continue;
            }
            // 이미 쓰던 보관함·브라우저 저장소와 맞물린 내부 이름은 그 글자만 지우고 나머지를 본다
            let mut rest = line.to_string();
            for kept in KEPT_INTERNAL {
                rest = rest.replace(kept, "");
            }
            let lower = rest.to_lowercase();
            if lower.contains("2nd-brain")
                || lower.contains("2nd brain")
                || lower.contains("2nd_brain")
            {
                left.push(format!(
                    "{}:{}: {}",
                    path.strip_prefix(&root).unwrap_or(path).display(),
                    n + 1,
                    t
                ));
            }
        }
    }
    assert!(left.is_empty(), "old name left:\n{}", left.join("\n"));
}
