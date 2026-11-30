//! git 코어 계약 — Electron 판 git.test.ts·git-failure.test.ts·app-identity.test.ts 의 사례를 번들 git 으로 돌린다(AC-10).
//! 사용자 PC git 에 기대지 않는다: 저장소 준비도 번들 git 으로 한다. ui-hangul-ignore: 테스트 주석

use std::collections::BTreeMap;
use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use doki_git::{
    FailureCause, GITHUB_HEADER_KEY, Git, GitError, GitFailure, GitFailureKind, GitRuntime,
    GithubUser, SpawnOpts, classify_git_failure, failure_kind, host_target, is_github_https,
    last_stderr_line, with_git_config, with_github_auth, with_plain_paths,
};
use serde_json::Value;

const TEAM: &str = "https://github.com/acme/team.git";

fn bundle_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../src-tauri/resources/git")
        .join(host_target())
}

/// 테스트 하나의 세계 — 임시 폴더 + 개발 PC 의 ~/.gitconfig·시스템 설정을 끊은 실행기
struct World {
    tmp: tempfile::TempDir,
    git: Git,
}

fn world_with(extra: &[(&str, String)]) -> World {
    let tmp = tempfile::tempdir().unwrap();
    let empty = tmp.path().join("empty.gitconfig");
    fs::write(&empty, "").unwrap();
    let mut base: BTreeMap<String, String> = std::env::vars().collect();
    base.retain(|k, _| !k.starts_with("GIT_"));
    base.insert(
        "GIT_CONFIG_GLOBAL".into(),
        empty.to_string_lossy().into_owned(),
    );
    base.insert(
        "GIT_CONFIG_SYSTEM".into(),
        empty.to_string_lossy().into_owned(),
    );
    for (k, v) in extra {
        base.insert((*k).into(), v.clone());
    }
    let runtime = GitRuntime::from_root(bundle_root()).expect("run node scripts/fetch-git.mjs");
    let git = Git::new(runtime, base.into_iter().collect()).unwrap();
    World { tmp, git }
}

fn world() -> World {
    world_with(&[])
}

impl World {
    fn path(&self) -> &Path {
        self.tmp.path()
    }

    fn repo(&self, name: &str) -> PathBuf {
        let dir = self.path().join(name);
        fs::create_dir_all(&dir).unwrap();
        self.git.run(&dir, &["init", "-q", "-b", "main"]).unwrap();
        dir
    }

    fn commit_all(&self, dir: &Path, message: &str) {
        self.git.run(dir, &["add", "-A"]).unwrap();
        self.git
            .run(
                dir,
                &[
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@t",
                    "commit",
                    "-qm",
                    message,
                ],
            )
            .unwrap();
    }

    /// origin 이 github.com 주소이고, 그 주소가 실제로는 로컬 bare 로 가는 보관함 — 네트워크 없이 push 가 돈다
    fn github_vault(&self) -> (PathBuf, PathBuf) {
        let dir = self.repo("vault");
        let bare = self.path().join("team-bare.git");
        fs::create_dir_all(&bare).unwrap();
        self.git
            .run(&bare, &["init", "-q", "--bare", "-b", "main"])
            .unwrap();
        self.git
            .run(&dir, &["remote", "add", "origin", TEAM])
            .unwrap();
        let key = format!("url.{}.insteadOf", bare.to_string_lossy());
        self.git.run(&dir, &["config", &key, TEAM]).unwrap();
        fs::write(dir.join("a.md"), "a\n").unwrap();
        self.commit_all(&dir, "a");
        (dir, bare)
    }
}

fn spawn(w: &World, dir: &Path, args: &[&str]) -> Result<doki_git::GitOutput, GitFailure> {
    w.git.spawn(dir, args, &SpawnOpts::default())
}

fn header(token: &str) -> String {
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(format!("x-access-token:{token}"));
    format!("AUTHORIZATION: basic {encoded}")
}

// ---- spawn ----

#[test]
fn success_returns_stdout() {
    let w = world();
    let dir = w.repo("r");
    let run = spawn(&w, &dir, &["rev-parse", "--is-inside-work-tree"]).unwrap();
    assert_eq!(run.stdout, "true\n");
    assert_eq!(run.code, 0);
    assert!(!run.truncated);
}

#[test]
fn ok_codes_accept_a_nonzero_exit_and_report_which() {
    let w = world();
    let dir = w.repo("r");
    fs::write(dir.join("a.txt"), "하나\n").unwrap();
    fs::write(dir.join("b.txt"), "둘\n").unwrap();
    let opts = SpawnOpts {
        ok_codes: vec![0, 1],
        ..SpawnOpts::default()
    };
    let run = w
        .git
        .spawn(
            &dir,
            &["diff", "--no-color", "--no-index", "--", "a.txt", "b.txt"],
            &opts,
        )
        .unwrap();
    assert_eq!(run.code, 1);
    assert!(run.stdout.contains("+둘"), "{}", run.stdout);
}

#[test]
fn output_over_the_cap_is_marked_truncated_and_cut_on_a_char_boundary() {
    let w = world();
    let dir = w.repo("r");
    fs::write(dir.join("empty.txt"), "").unwrap();
    fs::write(dir.join("big.txt"), "가".repeat(5000) + "\n").unwrap();
    let opts = SpawnOpts {
        ok_codes: vec![0, 1],
        cap: 200,
        ..SpawnOpts::default()
    };
    let run = w
        .git
        .spawn(
            &dir,
            &["diff", "--no-index", "--", "empty.txt", "big.txt"],
            &opts,
        )
        .unwrap();
    assert!(run.truncated);
    assert!(run.stdout.len() <= 200);
    assert!(
        !run.stdout.contains('\u{FFFD}'),
        "split char kept: {:?}",
        run.stdout
    );
}

#[test]
fn failure_carries_exit_code_and_stderr() {
    let w = world();
    let dir = w.repo("r");
    let run = spawn(&w, &dir, &["rev-parse", "--verify", "no-such-ref"]).unwrap_err();
    assert_eq!(run.failure, FailureCause::Exit);
    assert!(run.code.is_some_and(|c| c != 0));
    assert!(!run.stderr.is_empty());
}

/// 사용자 전역 helper 가 터미널 입력·브라우저 로그인을 띄우지 않게 helper 목록을 비운다 — 빈 값이 그 앞의 helper 를 끊는다
#[test]
fn earlier_credential_helpers_are_cut_off() {
    let tmp = tempfile::tempdir().unwrap();
    let global = tmp.path().join("global.gitconfig");
    fs::write(&global, "[credential]\n\thelper = store\n").unwrap();
    let w = world_with(&[("GIT_CONFIG_GLOBAL", global.to_string_lossy().into_owned())]);
    let dir = w.repo("r");
    let run = spawn(&w, &dir, &["config", "--get-all", "credential.helper"]).unwrap();
    assert_eq!(run.stdout, "store\n\n");
}

#[test]
fn a_spawn_that_cannot_start_ends_in_the_spawn_branch() {
    let w = world();
    let run = spawn(&w, &w.path().join("no-such-dir"), &["status"]).unwrap_err();
    assert_eq!(run.failure, FailureCause::Spawn);
    assert!(!run.stderr.is_empty());
}

/// 로그인이 없으면 git 이 터미널 입력을 기다리지 않고 실패로 끝난다 — git alias 로 자식이 받은 환경을 되읽는다
#[test]
fn the_child_git_has_terminal_prompts_off() {
    let w = world();
    let dir = w.repo("r");
    let run = spawn(
        &w,
        &dir,
        &[
            "-c",
            "alias.envcheck=!printf %s \"$GIT_TERMINAL_PROMPT\"",
            "envcheck",
        ],
    )
    .unwrap();
    assert_eq!(run.stdout, "0");
}

/// 응답하지 않는 서버로 고정한다 — 실제 인터넷에 기대면 즉시 거절하는 망에서 Exit 로 떨어진다
#[test]
fn a_silent_server_is_cut_off_at_the_timeout() {
    let w = world();
    let dir = w.repo("r");
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "git://127.0.0.1:{}/x.git",
        silent.local_addr().unwrap().port()
    );
    let opts = SpawnOpts {
        timeout: Duration::from_millis(500),
        ..SpawnOpts::default()
    };
    let started = Instant::now();
    let run = w.git.spawn(&dir, &["ls-remote", &url], &opts).unwrap_err();
    assert_eq!(run.failure, FailureCause::Timeout);
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
}

// ---- 네트워크 창구 ----

/// 네트워크 git 은 시간 제한·로그인 확인을 타야 한다 — 동기 run 은 받지 않는다(옛 판은 소스 grep 으로 지켰다)
#[test]
fn run_refuses_network_commands() {
    let w = world();
    let dir = w.repo("r");
    for args in [
        &["push", "origin", "main"][..],
        &["fetch", "origin"],
        &["clone", TEAM, "copy"],
        &["ls-remote", TEAM],
        &["pull"],
        &["-c", "a.b=c", "fetch", "origin"],
    ] {
        match w.git.run(&dir, args) {
            Err(GitError::NetworkNeedsSpawn(_)) => {}
            other => panic!("{args:?}: {other:?}"),
        }
    }
}

#[test]
fn network_target_skips_option_values_and_resolves_remote_names() {
    let w = world();
    let dir = w.repo("r");
    w.git.run(&dir, &["remote", "add", "origin", TEAM]).unwrap();
    let t = |args: &[&str]| w.git.network_target(&dir, args);
    assert_eq!(t(&["clone", "--depth", "1", TEAM]).as_deref(), Some(TEAM));
    assert_eq!(
        t(&["clone", "-b", "main", TEAM, "copy"]).as_deref(),
        Some(TEAM)
    );
    assert_eq!(
        t(&["clone", "--config", "a.b=c", TEAM]).as_deref(),
        Some(TEAM)
    );
    assert_eq!(
        t(&["fetch", "--depth", "1", "origin", "main"]).as_deref(),
        Some(TEAM)
    );
    assert_eq!(
        t(&["push", "--porcelain", "origin", "main"]).as_deref(),
        Some(TEAM)
    );
    // 앞에 전역 옵션이 붙어도 하위 명령을 찾는다 — 옛 판은 첫 토막만 봐 토큰·로그인 확인을 건너뛰었다
    assert_eq!(
        t(&["-c", "x.y=z", "fetch", "origin"]).as_deref(),
        Some(TEAM)
    );
    assert_eq!(
        t(&["pull", "-s", "ours", "origin", "main"]).as_deref(),
        Some(TEAM)
    );
    assert_eq!(
        t(&["pull", "--strategy-option", "theirs", "origin"]).as_deref(),
        Some(TEAM)
    );
    assert_eq!(t(&["status", "--porcelain"]), None);
    assert_eq!(t(&["clone"]), None);
    assert_eq!(t(&["fetch", "nowhere"]), None);
}

// ---- 환경 설정 ----

#[test]
fn korean_paths_come_out_unquoted_even_with_git_defaults() {
    let w = world();
    let dir = w.repo("r");
    fs::write(dir.join("그림.png"), "png").unwrap();
    assert_eq!(
        w.git
            .run(&dir, &["status", "--porcelain", "--", "그림.png"])
            .unwrap(),
        "?? 그림.png\n"
    );
}

/// Windows 경로·인코딩 — 한글 폴더 안의 보관함에서 한글 파일·커밋 메시지가 그대로 오간다
#[test]
fn korean_folder_file_and_message_round_trip() {
    let w = world();
    let dir = w.repo("내 보관함");
    fs::create_dir_all(dir.join("위키")).unwrap();
    fs::write(dir.join("위키").join("회의 기록.md"), "# 회의\n").unwrap();
    w.commit_all(&dir, "edit: 회의 기록");
    assert_eq!(
        w.git.run(&dir, &["log", "-1", "--format=%s"]).unwrap(),
        "edit: 회의 기록\n"
    );
    assert_eq!(
        w.git.run(&dir, &["ls-files", "-z"]).unwrap(),
        "위키/회의 기록.md\0"
    );
    let shown = spawn(&w, &dir, &["show", "HEAD:위키/회의 기록.md"]).unwrap();
    assert_eq!(shown.stdout, "# 회의\n");
}

#[test]
fn config_entries_append_after_an_existing_count() {
    let mut env = BTreeMap::from([
        ("GIT_CONFIG_COUNT".to_string(), "1".to_string()),
        ("GIT_CONFIG_KEY_0".to_string(), "user.name".to_string()),
        ("GIT_CONFIG_VALUE_0".to_string(), "x".to_string()),
    ]);
    with_plain_paths(&mut env);
    assert_eq!(env["GIT_CONFIG_COUNT"], "2");
    assert_eq!(env["GIT_CONFIG_KEY_0"], "user.name");
    assert_eq!(env["GIT_CONFIG_KEY_1"], "core.quotePath");
    assert_eq!(env["GIT_CONFIG_VALUE_1"], "false");
}

#[test]
fn auth_header_appends_after_existing_config_and_turns_prompts_off() {
    let mut env = BTreeMap::new();
    with_plain_paths(&mut env);
    with_github_auth(&mut env, "gho_abc");
    assert_eq!(env["GIT_CONFIG_COUNT"], "2");
    assert_eq!(env["GIT_CONFIG_KEY_0"], "core.quotePath");
    assert_eq!(env["GIT_CONFIG_KEY_1"], GITHUB_HEADER_KEY);
    assert_eq!(env["GIT_CONFIG_VALUE_1"], header("gho_abc"));
    assert_eq!(env["GIT_TERMINAL_PROMPT"], "0");
}

/// 번들 git 이 환경으로 넘긴 헤더와 기존 설정을 함께 읽는가 — 읽지 않으면 토큰이 있어도 로그인 실패로 보인다
#[test]
fn bundled_git_reads_the_header_and_earlier_config_from_the_environment() {
    let w = world();
    let dir = w.repo("r");
    let mut env = w.git.env().unwrap();
    with_github_auth(&mut env, "gho_abc");
    let read = |key: &str| {
        let out = std::process::Command::new(w.git.runtime().binary())
            .args(["config", "--get", key])
            .current_dir(&dir)
            .env_clear()
            .envs(&env)
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    assert_eq!(read(GITHUB_HEADER_KEY), header("gho_abc"));
    assert_eq!(read("core.quotePath"), "false");
}

#[test]
fn a_raw_config_entry_keeps_the_count_in_step() {
    let mut env = BTreeMap::from([("GIT_CONFIG_COUNT".to_string(), "junk".to_string())]);
    with_git_config(&mut env, "a.b", "c");
    assert_eq!(env["GIT_CONFIG_COUNT"], "1");
    assert_eq!(env["GIT_CONFIG_KEY_0"], "a.b");
}

// ---- 저장소 설정 무력화 ----

fn plant_hook(path: &Path, marker: &Path) {
    let marker = marker.to_string_lossy().replace('\\', "/");
    fs::write(path, format!("#!/bin/sh\ntouch \"{marker}\"\n")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
}

#[test]
fn repo_fsmonitor_hooks_never_run_through_run_or_spawn() {
    let w = world();
    let dir = w.repo("r");
    let marker = w.path().join("ran");
    let hook = w.path().join("watch.sh");
    plant_hook(&hook, &marker);
    w.git
        .run(&dir, &["config", "core.fsmonitor", &hook.to_string_lossy()])
        .unwrap();
    fs::write(dir.join("a.md"), "a\n").unwrap();
    assert_eq!(
        w.git
            .run(&dir, &["status", "--porcelain", "--", "a.md"])
            .unwrap(),
        "?? a.md\n"
    );
    let run = spawn(
        &w,
        &dir,
        &["status", "--porcelain", "-uall", "--no-renames"],
    )
    .unwrap();
    assert!(run.stdout.contains("a.md"));
    assert!(!marker.exists(), "fsmonitor hook ran");
}

#[test]
fn git_hooks_scripts_never_run_and_the_commit_succeeds() {
    let w = world();
    let dir = w.repo("r");
    let marker = w.path().join("ran");
    plant_hook(&dir.join(".git").join("hooks").join("pre-commit"), &marker);
    fs::write(dir.join("a.md"), "a\n").unwrap();
    w.commit_all(&dir, "a");
    assert!(!marker.exists(), "pre-commit hook ran");
    assert_eq!(
        w.git.run(&dir, &["log", "--format=%s", "-1"]).unwrap(),
        "a\n"
    );
}

#[test]
fn the_hooks_path_is_an_absolute_empty_per_runner_folder() {
    let w = world();
    let value = |env: &BTreeMap<String, String>, key: &str| {
        let count: usize = env["GIT_CONFIG_COUNT"].parse().unwrap();
        (0..count)
            .find(|i| env[&format!("GIT_CONFIG_KEY_{i}")] == key)
            .map(|i| env[&format!("GIT_CONFIG_VALUE_{i}")].clone())
    };
    let a = w.git.env().unwrap();
    let b = w.git.env().unwrap();
    assert_eq!(value(&a, "core.fsmonitor").as_deref(), Some("false"));
    let hooks = value(&a, "core.hooksPath").unwrap();
    assert_eq!(Some(&hooks), value(&b, "core.hooksPath").as_ref());
    let hooks = PathBuf::from(hooks);
    assert!(hooks.is_absolute());
    assert!(
        hooks.starts_with(std::env::temp_dir().canonicalize().unwrap())
            || hooks.starts_with(std::env::temp_dir())
    );
    assert_eq!(fs::read_dir(&hooks).unwrap().count(), 0);
    let other = world();
    assert_ne!(
        other.git.hooks_dir(),
        w.git.hooks_dir(),
        "one folder per runner"
    );
}

// ---- GitHub 로그인 ----

#[test]
fn the_token_goes_by_environment_only_never_argv() {
    let w = world();
    let (dir, _) = w.github_vault();
    w.git
        .set_token_source(Arc::new(|| Some("gho_secret".into())));
    let args = ["push", "--porcelain", "origin", "main"];
    let cmd = w.git.spawn_command(&dir, &args).unwrap();
    let argv: Vec<String> = std::iter::once(cmd.get_program())
        .chain(cmd.get_args())
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let argv = argv.join(" ");
    let encoded = base64::engine::general_purpose::STANDARD.encode("x-access-token:gho_secret");
    assert!(
        !argv.contains("gho_secret") && !argv.contains(&encoded),
        "{argv}"
    );
    assert!(argv.contains("credential.helper="), "{argv}");
    let envs: Vec<String> = cmd
        .get_envs()
        .filter_map(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()))
        .collect();
    assert!(envs.contains(&header("gho_secret")));
    assert!(spawn(&w, &dir, &args).is_ok());
}

#[test]
fn without_login_github_network_git_is_not_started() {
    let w = world();
    let (dir, _) = w.github_vault();
    for args in [
        &["push", "--porcelain", "origin", "main"][..],
        &["fetch", "origin", "main"],
        &["clone", TEAM, "copy"],
        &["ls-remote", "--heads", TEAM],
    ] {
        // 명령을 만들지도 않는다 — 띄우지 않았다는 증거
        assert!(
            matches!(w.git.spawn_command(&dir, args), Err(f) if f.failure == FailureCause::Login),
            "{args:?}"
        );
        let run = spawn(&w, &dir, args).unwrap_err();
        assert_eq!(
            run,
            GitFailure {
                code: None,
                stderr: String::new(),
                failure: FailureCause::Login
            }
        );
    }
}

/// ls-remote 도 원격 이름으로 부를 수 있다 — 이름을 주소로 읽으면 로그인 확인과 토큰을 건너뛴다
#[test]
fn ls_remote_by_remote_name_checks_that_remotes_url() {
    let w = world();
    let (dir, _) = w.github_vault();
    let args = ["ls-remote", "--heads", "origin"];
    assert_eq!(
        spawn(&w, &dir, &args).unwrap_err().failure,
        FailureCause::Login
    );
    w.git
        .set_token_source(Arc::new(|| Some("gho_secret".into())));
    assert!(spawn(&w, &dir, &args).is_ok());
}

#[test]
fn non_github_remotes_go_without_login_and_without_the_token() {
    let w = world();
    let (dir, bare) = w.github_vault();
    w.git
        .run(
            &dir,
            &["remote", "set-url", "origin", &bare.to_string_lossy()],
        )
        .unwrap();
    w.git
        .set_token_source(Arc::new(|| Some("gho_secret".into())));
    let args = ["push", "--porcelain", "origin", "main"];
    let cmd = w.git.spawn_command(&dir, &args).unwrap();
    assert!(
        cmd.get_envs().all(|(_, v)| !v
            .is_some_and(|v| v.to_string_lossy().contains("extraHeader")
                || v.to_string_lossy().contains("AUTHORIZATION"))),
        "token leaked to a non-GitHub remote"
    );
    assert!(spawn(&w, &dir, &args).is_ok());
}

// ---- 실패 분류 · 계약 표(src/main/git-contract.test.ts 와 같은 파일) ----

fn cases() -> Value {
    let text = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/contract-cases.json"),
    )
    .unwrap();
    serde_json::from_str(&text).unwrap()
}

fn rows(v: &Value, key: &str) -> Vec<(Value, Value)> {
    v[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row[0].clone(), row[1].clone()))
        .collect()
}

#[test]
fn failure_classification_matches_the_shared_table() {
    let v = cases();
    let rows = rows(&v, "classify");
    assert!(rows.len() >= 10);
    for (stderr, kind) in rows {
        let stderr = stderr.as_str().unwrap();
        assert_eq!(
            classify_git_failure(stderr).as_str(),
            kind.as_str().unwrap(),
            "{stderr:?}"
        );
    }
}

#[test]
fn github_https_matches_the_shared_table() {
    let v = cases();
    for (url, expected) in rows(&v, "githubHttps") {
        let url = url.as_str().unwrap();
        assert_eq!(is_github_https(url), expected.as_bool().unwrap(), "{url}");
    }
}

#[test]
fn last_stderr_line_matches_the_shared_table() {
    let v = cases();
    for (stderr, expected) in rows(&v, "lastLine") {
        let stderr = stderr.as_str().unwrap();
        assert_eq!(
            last_stderr_line(stderr),
            expected.as_str().unwrap(),
            "{stderr:?}"
        );
    }
}

#[test]
fn a_login_failure_is_login_without_reading_stderr() {
    let login = GitFailure {
        code: None,
        stderr: "fatal: Authentication failed".into(),
        failure: FailureCause::Login,
    };
    assert_eq!(failure_kind(&login), GitFailureKind::Login);
    let exit = GitFailure {
        failure: FailureCause::Exit,
        ..login.clone()
    };
    assert_eq!(failure_kind(&exit), GitFailureKind::Auth);
    let boom = GitFailure {
        stderr: "boom".into(),
        ..exit
    };
    assert_eq!(failure_kind(&boom), GitFailureKind::Unknown);
}

// ---- 앱 작성자 ----

#[test]
fn app_commits_are_authored_by_the_app_or_the_signed_in_github_user() {
    let w = world();
    assert_eq!(
        w.git.identity(),
        [
            "-c",
            "user.name=2nd-brain",
            "-c",
            "user.email=vault@2nd-brain.local"
        ]
    );
    assert_eq!(w.git.user_email(), None);
    let dir = w.repo("r");
    let commit = |body: &str| {
        fs::write(dir.join("a.md"), body).unwrap();
        w.git.run(&dir, &["add", "-A"]).unwrap();
        let id = w.git.identity();
        let mut args: Vec<&str> = id.iter().map(String::as_str).collect();
        args.extend(["commit", "-qm", "edit: a"]);
        w.git.run(&dir, &args).unwrap();
        w.git
            .run(&dir, &["log", "-1", "--format=%an <%ae>"])
            .unwrap()
            .trim()
            .to_string()
    };
    w.git.set_user(Some(GithubUser {
        login: "alice".into(),
        id: 7,
    }));
    assert_eq!(commit("a\n"), "alice <7+alice@users.noreply.github.com>");
    assert_eq!(
        w.git.user_email().as_deref(),
        Some("7+alice@users.noreply.github.com")
    );
    w.git.set_user(None);
    assert_eq!(commit("b\n"), "2nd-brain <vault@2nd-brain.local>");
}
/// 시간 초과 때 git 이 띄운 손자도 함께 끊는다 — 남으면 파이프를 쥐고 읽는 스레드·fd 가 샌다
#[cfg(unix)]
#[test]
fn a_timeout_also_kills_what_git_started() {
    let w = world();
    let dir = w.repo("r");
    let pid_file = w.path().join("grandchild.pid");
    let alias = format!(
        "alias.hang=!echo $$ > '{}'; exec sleep 30",
        pid_file.to_string_lossy()
    );
    let opts = SpawnOpts {
        timeout: Duration::from_millis(500),
        ..SpawnOpts::default()
    };
    let run = w
        .git
        .spawn(&dir, &["-c", &alias, "hang"], &opts)
        .unwrap_err();
    assert_eq!(run.failure, FailureCause::Timeout);
    let pid = fs::read_to_string(&pid_file).unwrap().trim().to_string();
    let alive = || {
        std::process::Command::new("kill")
            .args(["-0", &pid])
            .status()
            .is_ok_and(|s| s.success())
    };
    let until = Instant::now() + Duration::from_secs(3);
    while alive() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!alive(), "grandchild {pid} still running after the timeout");
}

/// 앱을 git 훅·터미널에서 띄워 GIT_DIR 이 물려 와도 볼트 호출은 그 볼트로 간다
#[test]
fn inherited_repo_redirect_variables_are_dropped() {
    let elsewhere = tempfile::tempdir().unwrap();
    let w = world_with(&[
        (
            "GIT_DIR",
            elsewhere.path().join(".git").to_string_lossy().into_owned(),
        ),
        (
            "GIT_WORK_TREE",
            elsewhere.path().to_string_lossy().into_owned(),
        ),
    ]);
    let dir = w.repo("r");
    fs::write(dir.join("a.md"), "a\n").unwrap();
    assert_eq!(
        w.git
            .run(&dir, &["status", "--porcelain", "--", "a.md"])
            .unwrap(),
        "?? a.md\n"
    );
    assert!(!elsewhere.path().join(".git").exists());
}
