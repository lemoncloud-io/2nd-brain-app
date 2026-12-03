//! 스파이크 A — 번들 git 이 사용자 PC git 없이 돈다. ui-hangul-ignore: 테스트 주석
//! 번들은 `node scripts/fetch-git.mjs` 가 `src-tauri/resources/git/<target>/` 에 푼다.

use std::path::PathBuf;

use doki_git::{GitError, GitRuntime, host_target};

fn bundle_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../src-tauri/resources/git")
        .join(host_target())
}

#[test]
fn bundled_git_runs_without_system_git_on_path() {
    let root = bundle_root();
    assert!(
        root.exists(),
        "run `node scripts/fetch-git.mjs` first: {}",
        root.display()
    );
    let git = GitRuntime::from_root(&root).expect("bundle present");
    // PATH 에 시스템 git 이 없는 상태 — 번들 경로만으로 돌아야 한다
    let base = vec![("PATH".to_string(), "/nonexistent".to_string())];
    let version = git.version(&base).expect("git --version");
    assert!(
        version.starts_with("git version 2."),
        "unexpected: {version}"
    );
}

#[test]
fn missing_bundle_is_an_error_not_a_fallback_to_system_git() {
    let empty = tempfile::tempdir().unwrap();
    match GitRuntime::from_root(empty.path()) {
        Err(GitError::BundleMissing(path)) => assert!(path.starts_with(empty.path())),
        other => panic!("expected BundleMissing, got {other:?}"),
    }
}
#[test]
fn bundle_bin_goes_first_and_existing_path_is_kept() {
    let git = GitRuntime::from_root(bundle_root()).expect("bundle present");
    // Windows 는 부모 환경이 `Path` 로 올 수 있다 — 대소문자 무시로 합쳐야 기존 항목이 남는다
    let key = if cfg!(windows) { "Path" } else { "PATH" };
    let base = vec![(key.to_string(), "/keep/me".to_string())];
    let env = git.env(&base).expect("env");
    let path = env.get("PATH").expect("PATH set");
    let parts: Vec<_> = std::env::split_paths(path).collect();
    assert!(
        parts.first().unwrap().starts_with(git.root()),
        "bundle first: {path}"
    );
    assert!(
        parts.iter().any(|p| p == std::path::Path::new("/keep/me")),
        "kept: {path}"
    );
    assert_eq!(
        env.keys()
            .filter(|k| k.eq_ignore_ascii_case("PATH"))
            .count(),
        1
    );
}

/// fetch-git.mjs 는 내장 명령 링크(git-add -> git 등)를 지운다(Tauri 가 링크를 사본으로 풀어 번들이 10배가 돼서).
/// 상대편 git 이 이름으로 띄우는 upload-pack·receive-pack 은 남겨야 한다 — 로컬 경로 clone·push 가 pack 프로토콜로 돈다
#[test]
fn the_pruned_bundle_still_clones_and_pushes_over_the_pack_protocol() {
    let git = GitRuntime::from_root(bundle_root()).expect("bundle present");
    let base = vec![("PATH".to_string(), "/nonexistent".to_string())];
    let dir = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        let out = git
            .command(args, &base)
            .expect("command")
            .current_dir(dir.path())
            .output()
            .expect("spawn git");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run(&["init", "-q", "src"]);
    run(&[
        "-C",
        "src",
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@example.com",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "first",
    ]);
    run(&["init", "-q", "--bare", "remote.git"]);
    // --no-local: 하드 링크 복사 대신 upload-pack 을 띄운다
    run(&["clone", "-q", "--no-local", "src", "copy"]);
    run(&[
        "-C",
        "src",
        "push",
        "-q",
        "../remote.git",
        "HEAD:refs/heads/main",
    ]);
}
