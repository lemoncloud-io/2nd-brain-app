//! 엔진 CLI 찾기·로그인·설치 — Electron 판 `claude-cli.test.ts`·`resolve-cli.test.ts`·`install-cli.test.ts` 사례를 같은
//! 가짜 CLI·가짜 설치기(`test/fixtures/fake-claude`·`fake-installer`)로. 가짜가 sh 스크립트라 unix 에서만 돈다.
//! ui-hangul-ignore: 테스트 주석
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use doki_cli::claude::{claude_auth_status, logout_claude};
use doki_cli::codex::{codex_auth_status, logout_codex};
use doki_cli::install::{InstallFailure, InstallOptions, InstallResult, Installer};
use doki_cli::resolve::{Env, exec, resolve_cli, resolve_program};
use doki_cli::{AuthState, CliInfo, EngineKind, MissingKind};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test/fixtures")
}

fn fake(name: &str) -> String {
    fixtures()
        .join("fake-claude")
        .join(name)
        .join("claude")
        .to_string_lossy()
        .into_owned()
}

fn env(pairs: &[(&str, &str)]) -> Env {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

fn alive(pid: i32) -> bool {
    nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_ok()
}

async fn until(mut check: impl FnMut() -> bool) {
    let started = Instant::now();
    while !check() {
        assert!(started.elapsed() < Duration::from_secs(5), "until timeout");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn the_override_path_wins_and_a_failing_binary_is_rejected() {
    let found = resolve_cli(EngineKind::Claude, Some(&fake("ok")), &env(&[])).await;
    assert_eq!(
        found,
        CliInfo::Found {
            path: fake("ok"),
            version: "2.1.0 (Claude Code)".into()
        }
    );
    // broken 설정값은 기각 — 나머지 후보도 없어 미설치
    let missing = resolve_cli(
        EngineKind::Claude,
        Some(&fake("broken")),
        &env(&[("HOME", "/nonexistent"), ("PATH", "/nonexistent")]),
    )
    .await;
    assert!(matches!(
        missing,
        CliInfo::Missing {
            kind: MissingKind::NotInstalled,
            ..
        }
    ));
}

#[tokio::test]
async fn a_non_executable_override_is_a_spawn_failure_not_a_missing_cli() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("claude");
    fs::write(&file, "#!/bin/sh\necho 1\n").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    if nix::unistd::geteuid().is_root() {
        return;
    }
    let path = file.to_string_lossy().into_owned();
    let info = resolve_cli(
        EngineKind::Claude,
        Some(&path),
        &env(&[("HOME", "/nonexistent"), ("PATH", "/nonexistent")]),
    )
    .await;
    let CliInfo::Missing {
        kind,
        label,
        detail,
        ..
    } = info
    else {
        panic!("expected missing, got {info:?}");
    };
    assert_eq!(kind, MissingKind::SpawnFailed);
    assert_eq!(label, "Claude");
    assert!(detail.starts_with(&format!("{path}: ")), "{detail}");
    // 없는 파일은 원인을 남긴다
    let run = exec(
        "/nonexistent/claude",
        &["--version"],
        &env(&[]),
        Duration::from_secs(5),
    )
    .await;
    assert_eq!(run.code, -1);
    assert!(run.spawn_error.is_some());
}

#[tokio::test]
async fn auth_status_reads_logged_in_logged_out_and_rejects_garbage() {
    let e = env(&[]);
    assert_eq!(
        claude_auth_status(&fake("logged-in"), &e).await.unwrap(),
        AuthState {
            logged_in: true,
            email: Some("user@example.com".into()),
            auth_method: Some("claude.ai".into()),
            unknown: false
        }
    );
    let out = claude_auth_status(&fake("logged-out"), &e).await.unwrap();
    assert!(!out.logged_in);
    // --version 만 답하는 CLI 의 auth status 는 실패
    assert!(claude_auth_status(&fake("ok"), &e).await.is_err());
}

#[tokio::test]
async fn logout_waits_and_a_failure_carries_its_reason() {
    let e = env(&[]);
    assert_eq!(logout_claude(&fake("logged-in"), &e).await, Ok(()));
    let err = logout_claude(&fake("logged-out"), &e).await.unwrap_err();
    assert!(err.contains("exit 1"), "{err}");
}

struct Home {
    _dir: tempfile::TempDir,
    home: PathBuf,
    markers: PathBuf,
}

impl Home {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().to_path_buf();
        let markers = home.join("userData").join("installed-cli");
        Self {
            _dir: dir,
            home,
            markers,
        }
    }

    fn options(&self, installer: &str) -> InstallOptions {
        let mut options = InstallOptions::new(
            env(&[
                ("HOME", &self.home.to_string_lossy()),
                ("PATH", "/usr/bin:/bin"),
            ]),
            self.markers.clone(),
        );
        options.command = Some((
            fixtures()
                .join("fake-installer")
                .join(installer)
                .to_string_lossy()
                .into_owned(),
            Vec::new(),
        ));
        options
    }

    fn marker(&self, name: &str) -> bool {
        self.markers.join(name).exists()
    }

    fn pid(&self, file: &str) -> i32 {
        fs::read_to_string(self.home.join(file))
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    }
}

fn ok(version: &str) -> InstallResult {
    InstallResult {
        ok: true,
        version: Some(version.into()),
        reason: None,
        detail: String::new(),
    }
}

fn failed(reason: InstallFailure, detail: &str) -> InstallResult {
    InstallResult {
        ok: false,
        version: None,
        reason: Some(reason),
        detail: detail.into(),
    }
}

#[tokio::test]
async fn an_install_finds_the_cli_again_and_leaves_binary_and_config_markers() {
    let h = Home::new();
    let result = Installer::new()
        .install(EngineKind::Claude, h.options("ok"))
        .await;
    assert_eq!(result, ok("2.1.0 (Claude Code)"));
    assert!(h.marker("claude"));
    assert!(h.marker("claude.config"));
    // 확정은 이름 바꾸기 — 반쯤 남은 .pending 이 다음 설치를 헷갈리게 하지 않는다
    assert!(!h.marker("claude.pending"));
    assert!(!h.marker("claude.config.pending"));
}

#[tokio::test]
async fn the_codex_installer_gets_the_no_prompt_variable() {
    let h = Home::new();
    let result = Installer::new()
        .install(EngineKind::Codex, h.options("prompting"))
        .await;
    assert_eq!(result, ok("codex-cli 0.155.1"));
    assert!(h.marker("codex") && h.marker("codex.config"));
}

#[tokio::test]
async fn a_config_folder_that_existed_before_is_not_marked_ours() {
    let h = Home::new();
    fs::create_dir(h.home.join(".claude")).unwrap();
    Installer::new()
        .install(EngineKind::Claude, h.options("ok"))
        .await;
    assert!(h.marker("claude"));
    assert!(!h.marker("claude.config"));
}

#[tokio::test]
async fn an_installed_cli_skips_the_installer_and_leaves_no_marker() {
    let h = Home::new();
    let installer = Installer::new();
    installer.install(EngineKind::Claude, h.options("ok")).await;
    fs::remove_dir_all(&h.markers).unwrap();
    // 돌았다면 exit 6 으로 실패했을 설치기
    let result = installer
        .install(EngineKind::Claude, h.options("fail"))
        .await;
    assert!(result.ok);
    assert!(!h.markers.exists());
}

#[tokio::test]
async fn pending_markers_from_an_interrupted_install_are_dropped() {
    let h = Home::new();
    let installer = Installer::new();
    installer.install(EngineKind::Claude, h.options("ok")).await;
    fs::remove_dir_all(&h.markers).unwrap();
    fs::create_dir_all(&h.markers).unwrap();
    fs::write(h.markers.join("claude.pending"), "").unwrap();
    fs::write(h.markers.join("claude.config.pending"), "").unwrap();
    assert!(
        installer
            .install(EngineKind::Claude, h.options("ok"))
            .await
            .ok
    );
    assert!(!h.marker("claude"));
    assert!(!h.marker("claude.pending"));
    assert!(!h.marker("claude.config.pending"));
}

#[tokio::test]
async fn an_old_marker_without_a_cli_is_judged_again() {
    let h = Home::new();
    fs::create_dir_all(&h.markers).unwrap();
    fs::write(h.markers.join("claude.config"), "").unwrap();
    fs::create_dir(h.home.join(".claude")).unwrap();
    Installer::new()
        .install(EngineKind::Claude, h.options("ok"))
        .await;
    assert!(h.marker("claude"));
    assert!(!h.marker("claude.config"));
}

#[tokio::test]
async fn installer_failures_carry_the_last_stderr_line_and_leave_no_marker() {
    let h = Home::new();
    let installer = Installer::new();
    assert_eq!(
        installer
            .install(EngineKind::Claude, h.options("long-stderr"))
            .await,
        failed(InstallFailure::Exit, "final reason")
    );
    assert_eq!(
        installer
            .install(EngineKind::Claude, h.options("fail"))
            .await,
        failed(
            InstallFailure::Exit,
            "curl: (6) Could not resolve host: claude.ai"
        )
    );
    assert!(!h.markers.exists());
    let not_found = installer
        .install(EngineKind::Claude, h.options("no-binary"))
        .await;
    assert_eq!(not_found.reason, Some(InstallFailure::NotFound));
    assert!(!h.markers.exists());
}

#[tokio::test]
async fn a_marker_that_cannot_be_written_stops_the_install_before_it_runs() {
    let h = Home::new();
    // userData 자리에 파일을 둬 폴더를 못 만들게 한다
    fs::write(h.home.join("userData"), "").unwrap();
    let result = Installer::new()
        .install(EngineKind::Claude, h.options("ok"))
        .await;
    assert_eq!(result.reason, Some(InstallFailure::Exit));
    assert!(!h.home.join(".local/bin/claude").exists());
}

#[tokio::test]
async fn a_timeout_ends_the_installer_and_its_children() {
    let h = Home::new();
    let mut options = h.options("hang");
    options.timeout = Duration::from_millis(400);
    let result = Installer::new().install(EngineKind::Claude, options).await;
    assert_eq!(result, failed(InstallFailure::Timeout, ""));
    assert!(!h.markers.exists());
    let child = h.pid("child.pid");
    until(|| !alive(child)).await;
}

#[tokio::test]
async fn an_installer_that_ignores_sigterm_is_killed_after_the_grace() {
    let h = Home::new();
    let mut options = h.options("stubborn");
    options.timeout = Duration::from_millis(300);
    options.kill_grace = Duration::from_millis(200);
    let result = Installer::new().install(EngineKind::Claude, options).await;
    assert_eq!(result.reason, Some(InstallFailure::Timeout));
    let pid = h.pid("installer.pid");
    until(|| !alive(pid)).await;
}

#[tokio::test]
async fn quitting_the_app_cancels_a_running_install() {
    let h = Home::new();
    let installer = Arc::new(Installer::new());
    let running = {
        let installer = Arc::clone(&installer);
        let options = h.options("hang");
        tokio::spawn(async move { installer.install(EngineKind::Claude, options).await })
    };
    until(|| h.home.join("child.pid").exists()).await;
    installer.cancel_all();
    assert_eq!(
        running.await.unwrap(),
        failed(InstallFailure::Cancelled, "")
    );
    assert!(!h.markers.exists());
    let child = h.pid("child.pid");
    until(|| !alive(child)).await;
}

#[tokio::test]
async fn quitting_kills_the_installer_without_waiting_for_the_runtime() {
    let h = Home::new();
    let installer = Arc::new(Installer::new());
    let running = {
        let installer = Arc::clone(&installer);
        let options = h.options("hang");
        tokio::spawn(async move { installer.install(EngineKind::Claude, options).await })
    };
    until(|| h.home.join("child.pid").exists()).await;
    let child = h.pid("child.pid");
    installer.cancel_all();
    // 단일 스레드 런타임을 막고 기다린다 — 설치 태스크는 깨지 못하니 죽였다면 cancel_all 이 직접 죽인 것이다
    let started = Instant::now();
    while alive(child) {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "installer survived cancel_all"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        running.await.unwrap(),
        failed(InstallFailure::Cancelled, "")
    );
}

#[tokio::test]
async fn a_second_call_during_an_install_waits_for_the_same_one() {
    let h = Home::new();
    let script = h.home.join("count-installer");
    fs::write(
        &script,
        "#!/bin/sh\necho run >> \"$HOME/runs\"\nsleep 0.3\nmkdir -p \"$HOME/.local/bin\"\nprintf '#!/bin/sh\\necho \"2.1.0 (Claude Code)\"\\n' > \"$HOME/.local/bin/claude\"\nchmod +x \"$HOME/.local/bin/claude\"\n",
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let installer = Installer::new();
    let mut a = h.options("ok");
    a.command = Some((script.to_string_lossy().into_owned(), Vec::new()));
    let mut b = h.options("ok");
    b.command = a.command.clone();
    let (first, second) = tokio::join!(
        installer.install(EngineKind::Claude, a),
        installer.install(EngineKind::Claude, b)
    );
    assert_eq!(first, second);
    assert!(first.ok);
    assert_eq!(fs::read_to_string(h.home.join("runs")).unwrap(), "run\n");
}

fn collecting(options: &mut InstallOptions) -> Arc<Mutex<Vec<String>>> {
    let lines = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&lines);
    options.on_line = Arc::new(move |l| sink.lock().unwrap().push(l));
    lines
}

#[tokio::test]
async fn the_last_output_without_a_newline_is_still_a_line() {
    let h = Home::new();
    let mut options = h.options("no-newline");
    let lines = collecting(&mut options);
    Installer::new().install(EngineKind::Claude, options).await;
    assert_eq!(
        lines.lock().unwrap().last().map(String::as_str),
        Some("last words")
    );
}

#[tokio::test]
async fn a_flood_of_output_is_batched_under_200_chars_and_keeps_the_last_line() {
    let h = Home::new();
    let mut options = h.options("noisy");
    let lines = collecting(&mut options);
    Installer::new().install(EngineKind::Claude, options).await;
    let lines = lines.lock().unwrap();
    assert!(lines.len() < 50, "{}", lines.len());
    assert!(lines.iter().all(|l| l.chars().count() <= 200));
    assert!(lines.last().unwrap().starts_with("progress 299 "));
}

#[test]
fn the_fixture_dir_exists() {
    assert!(Path::new(&fake("ok")).exists());
}
fn fake_codex(name: &str) -> String {
    fixtures()
        .join("fake-codex")
        .join(name)
        .join("codex")
        .to_string_lossy()
        .into_owned()
}

#[tokio::test]
async fn codex_is_found_and_its_login_status_and_logout_are_read() {
    let empty = tempfile::tempdir().unwrap();
    let e = env(&[
        ("PATH", &empty.path().to_string_lossy()),
        ("HOME", &empty.path().to_string_lossy()),
    ]);
    assert_eq!(
        resolve_cli(EngineKind::Codex, Some(&fake_codex("logged-in")), &e).await,
        CliInfo::Found {
            path: fake_codex("logged-in"),
            version: "codex-cli 0.154.0".into()
        }
    );
    assert!(matches!(
        resolve_cli(EngineKind::Codex, None, &e).await,
        CliInfo::Missing { kind: MissingKind::NotInstalled, ref label, .. } if label == "Codex"
    ));
    let state = codex_auth_status(&fake_codex("logged-in"), &e)
        .await
        .unwrap();
    assert!(state.logged_in);
    assert_eq!(state.auth_method.as_deref(), Some("ChatGPT"));
    assert_eq!(
        codex_auth_status(&fake_codex("logged-out"), &e)
            .await
            .unwrap(),
        AuthState::default()
    );
    assert_eq!(logout_codex(&fake_codex("logged-in"), &e).await, Ok(()));
    assert!(logout_codex(&fake_codex("logged-out"), &e).await.is_err());
}
/// 엔진이 아닌 프로그램도 PATH 에서 `--version` 이 통하는 첫 후보를 쓰고, 없으면 None
#[tokio::test]
async fn resolve_program_finds_a_named_program_on_path() {
    let dir = tempfile::tempdir().unwrap();
    let tool = dir.path().join("doki-fake-tool");
    fs::write(&tool, "#!/bin/sh\necho v1.2.3\n").unwrap();
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
    let path = dir.path().to_string_lossy().into_owned();
    let e = env(&[("PATH", path.as_str()), ("HOME", "/nonexistent")]);
    assert_eq!(
        resolve_program("doki-fake-tool", &e).await.as_deref(),
        Some(tool.to_string_lossy().as_ref())
    );
    assert_eq!(resolve_program("doki-no-such-tool", &e).await, None);
}
