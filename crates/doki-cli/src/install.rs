//! 엔진 CLI 를 앱이 직접 설치한다 — 벤더 설치 스크립트를 돌리고, 끝나면 CLI 를 다시 찾아 확인한다(Electron 판 `install-cli.ts`).
//! 돌리는 명령은 아래 표에서만 나온다(렌더러 입력을 실행하지 않는다). 설치한 것은 `<app data>/installed-cli` 에 마커로 남긴다 —
//! 언인스톨러가 마커가 있는 것만 지운다. 원래 있던 CLI·설정은 마커가 없어 건드리지 않는다. ui-hangul-ignore: 개발자 주석

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use doki_engine::process::{kill_tree, terminate_tree};
use serde::Serialize;
use specta::Type;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::{Notify, mpsc, watch};
use tokio::time::Instant;

use crate::resolve::{Env, resolve_cli};
use crate::{CliInfo, EngineKind, MissingKind};

pub const TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// SIGTERM 을 무시하는 설치기는 끝나지 않는다 — 이만큼 뒤 강제로
pub const KILL_GRACE: Duration = Duration::from_secs(3);
const LINE_MAX: usize = 200;
const LINE_INTERVAL: Duration = Duration::from_millis(100);
/// 실패 사유로 쓰는 것은 stderr 의 마지막 줄뿐이다
const STDERR_TAIL: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum InstallFailure {
    /// 설치기가 실패로 끝났거나 설치 기록을 남길 수 없어 돌리지 않음
    Exit,
    Timeout,
    /// 설치기는 성공했는데 앱이 CLI 를 못 찾음
    NotFound,
    /// 앱이 꺼지며 끊김
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct InstallResult {
    pub ok: bool,
    pub version: Option<String>,
    pub reason: Option<InstallFailure>,
    pub detail: String,
}

impl InstallResult {
    fn installed(version: String) -> Self {
        Self {
            ok: true,
            version: Some(version),
            reason: None,
            detail: String::new(),
        }
    }

    fn failed(reason: InstallFailure, detail: impl Into<String>) -> Self {
        Self {
            ok: false,
            version: None,
            reason: Some(reason),
            detail: detail.into(),
        }
    }
}

/// 설치 명령의 정본 — 화면에 보여 주는 한 줄(`shared/cli-install.ts`)과 같은 표
/// 앱이 직접 돌리는 공식 설치 스크립트. 없으면(pi 는 npm 전역 설치라 Node.js 가 필요하다·opencode Windows) 화면이 명령을 안내한다
fn install_script(engine: EngineKind, windows: bool) -> Option<&'static str> {
    Some(match (engine, windows) {
        (EngineKind::Claude, false) => "curl -fsSL https://claude.ai/install.sh | bash",
        (EngineKind::Claude, true) => "irm https://claude.ai/install.ps1 | iex",
        // 설치 스크립트 방식 — npm 전역 설치와 달리 Node.js 를 따로 깔지 않아도 된다
        (EngineKind::Codex, false) => "curl -fsSL https://chatgpt.com/codex/install.sh | sh",
        (EngineKind::Codex, true) => "irm https://chatgpt.com/codex/install.ps1 | iex",
        // 공식 스크립트 — 바이너리를 ~/.opencode/bin 에 놓는다(Node.js 불필요)
        (EngineKind::Opencode, false) => "curl -fsSL https://opencode.ai/install | bash",
        (EngineKind::Opencode, true) | (EngineKind::Pi, _) => return None,
    })
}

/// 설치기에 얹는 환경 — 벤더 스크립트가 묻는 프롬프트를 끈다(Codex `CODEX_NON_INTERACTIVE`)
fn install_env(engine: EngineKind) -> &'static [(&'static str, &'static str)] {
    match engine {
        EngineKind::Claude | EngineKind::Pi | EngineKind::Opencode => &[],
        EngineKind::Codex => &[("CODEX_NON_INTERACTIVE", "1")],
    }
}

/// 앱이 직접 돌릴 실행 파일과 인자. Windows 는 PowerShell 을 절대경로로 — PATH 앞쪽의 다른 powershell.exe 가 대신 뜨지 않게
pub fn install_command(
    engine: EngineKind,
    windows: bool,
    env: &Env,
) -> Option<(String, Vec<String>)> {
    let script = install_script(engine, windows)?.to_string();
    if !windows {
        return Some(("/bin/bash".into(), vec!["-c".into(), script]));
    }
    let root = env
        .get("SystemRoot")
        .or_else(|| env.get("SYSTEMROOT"))
        .map_or("C:\\Windows", String::as_str);
    Some((
        format!("{root}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"),
        vec![
            "-NoProfile".into(),
            "-ExecutionPolicy".into(),
            "Bypass".into(),
            "-Command".into(),
            script,
        ],
    ))
}

/// 엔진이 홈 아래에 두는 설정·기록 — 설치 전에 하나라도 있었으면 우리 것이 아니다
fn config_paths(engine: EngineKind) -> &'static [&'static str] {
    match engine {
        EngineKind::Claude => &[".claude", ".claude.json"],
        EngineKind::Codex => &[".codex"],
        EngineKind::Pi => &[".pi"],
        EngineKind::Opencode => &[".opencode", ".config/opencode"],
    }
}

pub struct InstallOptions {
    pub env: Env,
    pub marker_dir: PathBuf,
    /// 테스트·e2e 주입구 — 없으면 정본 표의 명령
    pub command: Option<(String, Vec<String>)>,
    pub timeout: Duration,
    pub kill_grace: Duration,
    /// 설치기가 내는 최근 출력 한 줄(묶어서 100ms 마다)
    pub on_line: Arc<dyn Fn(String) + Send + Sync>,
}

impl InstallOptions {
    pub fn new(env: Env, marker_dir: PathBuf) -> Self {
        Self {
            env,
            marker_dir,
            command: None,
            timeout: TIMEOUT,
            kill_grace: KILL_GRACE,
            on_line: Arc::new(|_| {}),
        }
    }
}

struct Slot {
    cancelled: AtomicBool,
    cancel: Notify,
    /// 떠 있는 설치기 — 앱 종료는 태스크가 깨기를 기다리지 않고 여기서 바로 끝낸다
    pid: Mutex<Option<u32>>,
    done: watch::Sender<Option<InstallResult>>,
}

/// 진행 중인 설치 — 엔진마다 하나. 다시 부르면 같은 설치를 기다린다(창 둘에서 눌러도 설치기는 하나)
#[derive(Default)]
pub struct Installer {
    slots: Mutex<HashMap<EngineKind, Arc<Slot>>>,
}

/// 설치를 맡은 쪽이 중간에 버려져도 기다리는 쪽이 영영 멈추지 않게
struct Finish<'a> {
    installer: &'a Installer,
    engine: EngineKind,
    slot: Arc<Slot>,
}

impl Drop for Finish<'_> {
    fn drop(&mut self) {
        if self.slot.done.borrow().is_none() {
            self.slot
                .done
                .send_replace(Some(InstallResult::failed(InstallFailure::Cancelled, "")));
        }
        self.installer
            .slots
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.engine);
    }
}

impl Installer {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn install(&self, engine: EngineKind, options: InstallOptions) -> InstallResult {
        let (slot, mine) = {
            let mut slots = self.slots.lock().unwrap_or_else(PoisonError::into_inner);
            match slots.get(&engine) {
                Some(slot) => (Arc::clone(slot), false),
                None => {
                    let slot = Arc::new(Slot {
                        cancelled: AtomicBool::new(false),
                        cancel: Notify::new(),
                        pid: Mutex::new(None),
                        done: watch::channel(None).0,
                    });
                    slots.insert(engine, Arc::clone(&slot));
                    (slot, true)
                }
            }
        };
        if !mine {
            let mut rx = slot.done.subscribe();
            return match rx.wait_for(Option::is_some).await {
                Ok(result) => result
                    .clone()
                    .unwrap_or_else(|| InstallResult::failed(InstallFailure::Cancelled, "")),
                Err(_) => InstallResult::failed(InstallFailure::Cancelled, ""),
            };
        }
        let finish = Finish {
            installer: self,
            engine,
            slot: Arc::clone(&slot),
        };
        let result = run(engine, &options, &slot).await;
        finish.slot.done.send_replace(Some(result.clone()));
        drop(finish);
        result
    }

    /// 앱이 꺼질 때 — 설치기를 남겨 두면 주인 없는 curl·powershell 이 계속 돈다.
    /// 종료 콜백이 끝나면 런타임도 끝나 태스크가 깨지 못한다 — 묶음은 여기서 동기로 죽인다
    pub fn cancel_all(&self) {
        for slot in self
            .slots
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
        {
            slot.cancelled.store(true, Ordering::SeqCst);
            // 아직 기다리기 전이어도 표시가 남는다
            slot.cancel.notify_one();
            if let Some(pid) = slot
                .pid
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take()
            {
                kill_tree(Some(pid));
            }
        }
    }
}

fn last_line(text: &str) -> String {
    text.split(['\r', '\n'])
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .unwrap_or_default()
        .to_string()
}

fn tail(text: &str, max: usize) -> String {
    let skip = text.chars().count().saturating_sub(max);
    text.chars().skip(skip).collect()
}

fn remove_markers(markers: &[PathBuf], marker_dir: &Path) {
    for marker in markers {
        let pending = pending_of(marker);
        if let Err(err) = fs::remove_file(&pending)
            && err.kind() != std::io::ErrorKind::NotFound
        {
            eprintln!(
                "[doki] could not remove the install marker {}: {err}",
                pending.display()
            );
        }
    }
    // 다른 엔진의 마커가 있으면 비어 있지 않아 실패한다 — 그대로 둔다
    let _ = fs::remove_dir(marker_dir);
}

fn pending_of(marker: &Path) -> PathBuf {
    let mut name = marker.as_os_str().to_os_string();
    name.push(".pending");
    PathBuf::from(name)
}

/// 출력 묶기 — 설치기는 진행 막대를 초당 수백 줄 쏟는다. 마지막 줄만 100ms 마다 넘긴다
struct Lines {
    pending: String,
    latest: Option<String>,
    flush_at: Option<Instant>,
}

impl Lines {
    fn feed(&mut self, chunk: &str) {
        let joined = format!("{}{chunk}", self.pending);
        let mut parts: Vec<&str> = joined.split(['\r', '\n']).collect();
        self.pending = parts.pop().unwrap_or_default().to_string();
        let Some(line) = parts.iter().map(|p| p.trim()).rfind(|p| !p.is_empty()) else {
            return;
        };
        self.latest = Some(line.chars().take(LINE_MAX).collect());
        self.flush_at
            .get_or_insert_with(|| Instant::now() + LINE_INTERVAL);
    }

    fn flush(&mut self, on_line: &(dyn Fn(String) + Send + Sync)) {
        self.flush_at = None;
        if let Some(line) = self.latest.take() {
            on_line(line);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    Exit,
    Timeout,
    Cancelled,
}

async fn run(engine: EngineKind, options: &InstallOptions, slot: &Slot) -> InstallResult {
    let env = &options.env;
    let override_path = env.get(engine.override_env()).cloned();
    let find = || resolve_cli(engine, override_path.as_deref(), env);
    let marker_dir = &options.marker_dir;
    let names = [
        engine.name().to_string(),
        format!("{}.config", engine.name()),
    ];

    // 지난 설치가 도중에 끊겼으면 .pending 이 남아 있다 — 그 뒤에 보이는 CLI 가 우리 것인지 가릴 수 없어 버린다
    for name in &names {
        let _ = fs::remove_file(marker_dir.join(format!("{name}.pending")));
    }
    if let CliInfo::Found { version, .. } = find().await {
        return InstallResult::installed(version);
    }
    if slot.cancelled.load(Ordering::SeqCst) {
        return InstallResult::failed(InstallFailure::Cancelled, "");
    }
    let home = env.get(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    let had_config = home.is_none_or(|h| {
        config_paths(engine)
            .iter()
            .any(|p| Path::new(h).join(p).exists())
    });
    // 마커는 두 단계 — 설치 전에 .pending 으로 쓰고(기록할 수 없으면 깔지 않는다), 확인한 뒤 이름을 바꿔 확정한다.
    // CLI 는 없는데 남은 확정 마커도 옛 설치의 것이라 지우고 새로 판정한다
    let markers: Vec<PathBuf> = names
        .iter()
        .take(if had_config { 1 } else { 2 })
        .map(|n| marker_dir.join(n))
        .collect();
    let prepared = (|| -> std::io::Result<()> {
        for name in &names {
            match fs::remove_file(marker_dir.join(name)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        fs::create_dir_all(marker_dir)?;
        for marker in &markers {
            fs::write(pending_of(marker), "")?;
        }
        Ok(())
    })();
    if let Err(err) = prepared {
        return InstallResult::failed(
            InstallFailure::Exit,
            format!("could not write the install record — {err}"),
        );
    }
    let failed = |reason: InstallFailure, detail: String| {
        remove_markers(&markers, marker_dir);
        InstallResult::failed(reason, detail)
    };

    let Some((file, args)) = options
        .command
        .clone()
        .or_else(|| install_command(engine, cfg!(windows), env))
    else {
        // 앱이 돌릴 공식 스크립트가 없다 — 화면이 터미널 명령을 안내한다
        return failed(
            InstallFailure::Exit,
            format!("no installer for {} on this system", engine.name()),
        );
    };
    let mut cmd = Command::new(&file);
    cmd.args(&args)
        .env_clear()
        .envs(env)
        .envs(install_env(engine).iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    // 그룹 우두머리로 — 설치기가 띄운 curl·tar 까지 끝낼 수 있게
    #[cfg(unix)]
    cmd.process_group(0);
    #[cfg(windows)]
    cmd.creation_flags(doki_engine::process::CREATE_NO_WINDOW);
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) => return failed(InstallFailure::Exit, err.to_string()),
    };
    let pid = child.id();
    *slot.pid.lock().unwrap_or_else(PoisonError::into_inner) = pid;
    let (tx, mut rx) = mpsc::unbounded_channel::<(bool, String)>();
    for (is_err, stream) in [
        (
            false,
            child
                .stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
        ),
        (
            true,
            child
                .stderr
                .take()
                .map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
        ),
    ] {
        let Some(mut stream) = stream else { continue };
        let tx = tx.clone();
        tokio::spawn(async move {
            let mut buf = vec![0u8; 8192];
            while let Ok(n) = stream.read(&mut buf).await {
                if n == 0
                    || tx
                        .send((is_err, String::from_utf8_lossy(&buf[..n]).into_owned()))
                        .is_err()
                {
                    break;
                }
            }
        });
    }
    drop(tx);

    let mut lines = Lines {
        pending: String::new(),
        latest: None,
        flush_at: None,
    };
    let mut stderr = String::new();
    let mut why = Why::Exit;
    let deadline = Instant::now() + options.timeout;
    let mut force_at: Option<Instant> = None;
    let mut status = None;
    let mut readers_done = false;
    let far = Instant::now() + Duration::from_secs(365 * 24 * 3600);
    // 이미 걸린 취소(설치기를 띄우는 사이)
    if slot.cancelled.load(Ordering::SeqCst) {
        why = Why::Cancelled;
        terminate_tree(pid);
        force_at = Some(Instant::now() + options.kill_grace);
    }
    while status.is_none() || !readers_done {
        tokio::select! {
            chunk = rx.recv(), if !readers_done => match chunk {
                Some((is_err, text)) => {
                    if is_err {
                        stderr = tail(&format!("{stderr}{text}"), STDERR_TAIL);
                    }
                    lines.feed(&text);
                }
                None => readers_done = true,
            },
            exited = child.wait(), if status.is_none() => status = Some(exited),
            () = tokio::time::sleep_until(deadline), if why == Why::Exit => {
                why = Why::Timeout;
                terminate_tree(pid);
                force_at = Some(Instant::now() + options.kill_grace);
            }
            () = slot.cancel.notified(), if why == Why::Exit => {
                why = Why::Cancelled;
                terminate_tree(pid);
                force_at = Some(Instant::now() + options.kill_grace);
            }
            () = tokio::time::sleep_until(force_at.unwrap_or(far)), if force_at.is_some() => {
                force_at = None;
                kill_tree(pid);
            }
            () = tokio::time::sleep_until(lines.flush_at.unwrap_or(far)), if lines.flush_at.is_some() => {
                lines.flush(options.on_line.as_ref());
            }
        }
    }
    // 회수했다 — 같은 pid 를 다른 프로세스가 받기 전에 지운다
    slot.pid
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    // 개행 없이 끝난 마지막 조각도 줄이다
    lines.feed("\n");
    lines.flush(options.on_line.as_ref());

    match why {
        Why::Timeout => return failed(InstallFailure::Timeout, String::new()),
        Why::Cancelled => return failed(InstallFailure::Cancelled, String::new()),
        Why::Exit => {}
    }
    let code = status
        .and_then(Result::ok)
        .and_then(|s| s.code())
        .unwrap_or(-1);
    if code != 0 {
        return failed(InstallFailure::Exit, last_line(&stderr));
    }
    match find().await {
        CliInfo::Found { version, .. } => {
            for marker in &markers {
                // 설치는 된 것이다 — 마커 없이 남으면 언인스톨러가 이 CLI 를 남긴다(안전한 쪽)
                if let Err(err) = fs::rename(pending_of(marker), marker) {
                    eprintln!(
                        "[doki] could not commit the install marker {}: {err}",
                        marker.display()
                    );
                }
            }
            InstallResult::installed(version)
        }
        // 설치기는 성공했다는데 앱이 아는 자리에 없다 — 성공으로 넘기면 같은 "설치" 버튼만 다시 보인다
        CliInfo::Missing { kind, detail, .. } => failed(
            InstallFailure::NotFound,
            match kind {
                MissingKind::NotInstalled => format!(
                    "{} was not found after the installer finished",
                    engine.name()
                ),
                MissingKind::SpawnFailed => detail,
            },
        ),
    }
}
