//! 볼트 git 실행 단일 창구 — 번들 바이너리·저장소 설정 무력화·토큰 헤더·로그인 확인을 여기서 싣는다
//! (Electron 판 `git()`·`spawnGit`·`networkTarget`). git 은 이 모듈 밖에서 spawn 하지 않는다.
//! ui-hangul-ignore: 개발자 주석

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::thread;
use std::time::{Duration, Instant};

use crate::config::{Env, with_github_auth, with_plain_paths, without_repo_exec};
use crate::identity::{GithubUser, identity_args, noreply_email};
use crate::{GitError, GitRuntime};

/// 큰 보관함을 처음 올리거나 받는 git 은 오래 걸린다
pub const GIT_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// 모아 둘 출력 바이트 — 사람에게 보일 오류 문구 분량
pub const OUTPUT_CAP: usize = 4000;

const NETWORK: &[&str] = &["push", "fetch", "clone", "ls-remote", "pull"];

/// 값을 따로 받는 옵션 — 뒤 한 토막은 주소가 아니다(`-u`·`--porcelain` 같은 값 없는 깃발은 여기에 없다)
const VALUE_OPTS: &[&str] = &[
    "--depth",
    "--branch",
    "--origin",
    "--upload-pack",
    "--receive-pack",
    "--config",
    "--template",
    "--separate-git-dir",
    "--reference",
    "--jobs",
    "--shallow-since",
    "--shallow-exclude",
    "--filter",
    "--server-option",
    "-b",
    "-o",
    "-c",
    "-j",
    // pull 의 병합 전략
    "-s",
    "-X",
    "--strategy",
    "--strategy-option",
];

/// 부모 환경에서 넘어오면 모든 볼트 호출을 다른 저장소로 돌리는 변수 — 앱을 git 훅·터미널에서 띄운 경우
const REPO_REDIRECT_VARS: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
    "GIT_CONFIG_PARAMETERS",
];

/// 로그인 토큰을 읽는 곳 — 앱이 시작할 때 꽂는다. 꽂기 전·로그아웃이면 None
pub type TokenSource = Arc<dyn Fn() -> Option<String> + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitOutput {
    pub stdout: String,
    /// 종료 코드 — `ok_codes` 로 받아 준 실패 코드를 호출자가 다시 가릴 수 있다
    pub code: i32,
    /// `cap` 에 걸려 앞부분을 버렸다 — 출력이 결과인 호출은 이것을 실패로 읽는다
    pub truncated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureCause {
    Exit,
    Spawn,
    Timeout,
    /// GitHub 로 가는데 로그인하지 않아 띄우지 않았다
    Login,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitFailure {
    pub code: Option<i32>,
    pub stderr: String,
    pub failure: FailureCause,
}

impl GitFailure {
    fn new(failure: FailureCause, code: Option<i32>, stderr: impl Into<String>) -> Self {
        Self {
            code,
            stderr: stderr.into(),
            failure,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SpawnOpts {
    pub timeout: Duration,
    /// 성공으로 읽을 종료 코드 — `diff --no-index` 는 차이가 있으면 1 로 끝난다
    pub ok_codes: Vec<i32>,
    /// 모아 둘 stdout 바이트 — diff 처럼 출력이 결과면 늘린다
    pub cap: usize,
}

impl Default for SpawnOpts {
    fn default() -> Self {
        Self {
            timeout: GIT_TIMEOUT,
            ok_codes: vec![0],
            cap: OUTPUT_CAP,
        }
    }
}

/// 앞쪽 전역 옵션(`-c k=v`·`-C dir`·`--no-pager` 등)을 건너뛴 하위 명령과 그 뒤 인자
fn split_subcommand<'a>(args: &'a [&'a str]) -> Option<(&'a str, &'a [&'a str])> {
    let mut i = 0;
    while let Some(arg) = args.get(i) {
        if matches!(
            *arg,
            "-c" | "-C" | "--git-dir" | "--work-tree" | "--namespace"
        ) {
            i += 2;
        } else if arg.starts_with('-') {
            i += 1;
        } else {
            return Some((arg, &args[i + 1..]));
        }
    }
    None
}

fn is_network(args: &[&str]) -> bool {
    split_subcommand(args).is_some_and(|(command, _)| NETWORK.contains(&command))
}

/// extraHeader 키(`http.https://github.com/`)와 같은 접두만 — `www.github.com` 은 헤더가 실리지 않아 GitHub 로 보지 않는다
pub fn is_github_https(url: &str) -> bool {
    let url = url.trim();
    url.get(..19)
        .is_some_and(|head| head.eq_ignore_ascii_case("https://github.com/"))
}

/// 출력 꼬리를 모은다 — 상한을 넘으면 앞을 버리고 잘렸다고 표시한다
#[derive(Default)]
struct Tail {
    bytes: Vec<u8>,
    truncated: bool,
}

impl Tail {
    fn push(&mut self, chunk: &[u8], cap: usize) {
        self.bytes.extend_from_slice(chunk);
        if self.bytes.len() > cap {
            let cut = self.bytes.len() - cap;
            self.bytes.drain(..cut);
            self.truncated = true;
        }
    }

    /// 잘린 자리에서 갈라진 UTF-8 앞부분은 버린다 — 한글이 깨진 글자로 시작하지 않게
    fn text(&self) -> String {
        let start = if self.truncated {
            self.bytes
                .iter()
                .position(|b| b & 0xC0 != 0x80)
                .unwrap_or(self.bytes.len())
        } else {
            0
        };
        String::from_utf8_lossy(&self.bytes[start..]).into_owned()
    }
}

type Shared = Arc<Mutex<Tail>>;

fn lock(tail: &Shared) -> std::sync::MutexGuard<'_, Tail> {
    tail.lock().unwrap_or_else(PoisonError::into_inner)
}

fn drain(mut pipe: impl Read + Send + 'static, tail: Shared, cap: usize, done: mpsc::Sender<()>) {
    thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            match pipe.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => lock(&tail).push(&buf[..n], cap),
            }
        }
        let _ = done.send(());
    });
}

/// 끊은 자식은 따로 거둔다 — 기다리지 않고 결과를 바로 낸다.
/// unix 는 프로세스 그룹째 끊는다: git 이 띄운 손자(git-remote-https·alias 셸)가 파이프를 쥐고 남으면
/// 읽는 스레드 둘과 fd 가 새고 손자는 계속 돈다. Windows 는 git 본체만 — Job Object 는 s15(doki-engine 과 함께)
fn abandon(mut child: Child) {
    #[cfg(unix)]
    {
        use nix::sys::signal::{Signal, killpg};
        use nix::unistd::Pid;
        if let Ok(pid) = i32::try_from(child.id()) {
            let _ = killpg(Pid::from_raw(pid), Signal::SIGKILL);
        }
    }
    let _ = child.kill();
    thread::spawn(move || {
        let _ = child.wait();
    });
}

/// 볼트 git 실행기 — 앱에 하나. 번들 git 과 부모 환경을 쥐고, 로그인 토큰·작성자는 바뀔 때 꽂는다
pub struct Git {
    runtime: GitRuntime,
    base: Vec<(String, String)>,
    /// 훅이 심길 자리 없는 빈 폴더 — 실행기마다 하나, 예측 불가·0700. 실행기와 함께 지운다
    hooks: tempfile::TempDir,
    token: RwLock<TokenSource>,
    user: RwLock<Option<GithubUser>>,
}

impl std::fmt::Debug for Git {
    // 토큰·부모 환경은 찍지 않는다
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Git")
            .field("runtime", &self.runtime)
            .field("hooks", &self.hooks.path())
            .finish_non_exhaustive()
    }
}

impl Git {
    /// `base` 는 부모 환경 — 보통 `std::env::vars()`. 번들 git 변수와 저장소 설정 무력화를 그 위에 얹는다
    pub fn new(runtime: GitRuntime, mut base: Vec<(String, String)>) -> Result<Self, GitError> {
        base.retain(|(key, _)| {
            !REPO_REDIRECT_VARS
                .iter()
                .any(|var| key.eq_ignore_ascii_case(var))
        });
        let hooks = tempfile::Builder::new()
            .prefix("doki-no-hooks-")
            .tempdir()?;
        Ok(Self {
            runtime,
            base,
            hooks,
            token: RwLock::new(Arc::new(|| None)),
            user: RwLock::new(None),
        })
    }

    pub fn runtime(&self) -> &GitRuntime {
        &self.runtime
    }

    pub fn hooks_dir(&self) -> PathBuf {
        self.hooks.path().to_path_buf()
    }

    pub fn set_token_source(&self, source: TokenSource) {
        *self.token.write().unwrap_or_else(PoisonError::into_inner) = source;
    }

    fn token(&self) -> Option<String> {
        let source = self
            .token
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        source()
    }

    /// 지금 로그인한 사람 — 시작할 때·로그인·로그아웃 때 바꾼다
    pub fn set_user(&self, user: Option<GithubUser>) {
        *self.user.write().unwrap_or_else(PoisonError::into_inner) = user;
    }

    /// 내 커밋의 이메일 — 로그인하지 않았으면 None(앱 이름 커밋은 누구 것인지 가를 수 없다)
    pub fn user_email(&self) -> Option<String> {
        self.user
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(noreply_email)
    }

    /// 앱이 만드는 커밋 앞에 붙이는 작성자 인자(`identity_args`)
    pub fn identity(&self) -> Vec<String> {
        identity_args(
            self.user
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .as_ref(),
        )
    }

    /// 저장소 설정을 믿지 않는 실행 환경 — 번들 변수 + quotePath 고정 + 실행 무력화
    pub fn env(&self) -> Result<Env, GitError> {
        let mut env = self.runtime.env(&self.base)?;
        with_plain_paths(&mut env);
        without_repo_exec(&mut env, self.hooks.path());
        Ok(env)
    }

    fn command(&self, dir: &Path, args: &[&str], env: Env) -> Command {
        let mut cmd = Command::new(self.runtime.binary());
        cmd.args(args)
            .current_dir(dir)
            .env_clear()
            .envs(env)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // 제 프로세스 그룹 — 시간 초과 때 손자까지 한 번에 끊는다(`abandon`)
            cmd.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // CREATE_NO_WINDOW — 콘솔 창을 띄우지 않는다(`windowsHide`)
            cmd.creation_flags(0x0800_0000);
        }
        cmd
    }

    /// 로컬 git 조작 — 출력은 가공하지 않는다(`-z` 출력·파일 내용을 그대로 쓰는 호출자가 있다).
    /// 네트워크 명령은 받지 않는다: 시간 제한·로그인 확인이 없는 길로 원격에 가지 않게 `spawn` 만 쓴다
    pub fn run(&self, dir: &Path, args: &[&str]) -> Result<String, GitError> {
        if is_network(args) {
            return Err(GitError::NetworkNeedsSpawn(args.join(" ")));
        }
        let out = self.command(dir, args, self.env()?).output()?;
        if !out.status.success() {
            return Err(GitError::Failed {
                code: out.status.code(),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            });
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// 네트워크 git 이 갈 주소 — 원격 이름(`origin`)이면 그 원격에 적힌 주소. 네트워크 명령이 아니거나 모르면 None.
    /// 값을 받는 옵션(`--depth 1` 등)의 뒤 토막은 건너뛴다. `--opt=value` 형은 깃발 하나로 끝난다
    pub fn network_target(&self, dir: &Path, args: &[&str]) -> Option<String> {
        let (command, rest) = split_subcommand(args)?;
        if !NETWORK.contains(&command) {
            return None;
        }
        let mut skip_next = false;
        let target = rest.iter().find(|arg| {
            if skip_next {
                skip_next = false;
                return false;
            }
            if arg.starts_with('-') {
                skip_next = !arg.contains('=') && VALUE_OPTS.contains(arg);
                return false;
            }
            true
        })?;
        // clone 은 늘 주소다. 나머지는 주소 모양(`/`·`:`·`\`)이 아니면 원격 이름이다
        if command == "clone" || target.contains(['/', ':', '\\']) {
            return Some((*target).to_string());
        }
        let key = format!("remote.{target}.url");
        self.run(dir, &["config", "--get", &key])
            .ok()
            .map(|url| url.trim().to_string())
    }

    /// 테스트가 argv·환경을 직접 보는 자리 — 반환한 `Command` 는 토큰 헤더를 환경에 쥐고 있으니 찍거나 오류에 담지 않는다.
    #[doc(hidden)]
    /// `spawn` 이 띄울 명령 — 로그인이 필요한데 없으면 만들지 않고 `Login` 실패. 테스트가 argv·환경을 직접 본다.
    /// credential.helper 를 비운다: 사용자 전역 helper 가 브라우저 로그인·터미널 입력을 띄우지 않게.
    /// GIT_TERMINAL_PROMPT=0: 자격이 모자라면 기다리지 않고 실패로 끝난다
    pub fn spawn_command(&self, dir: &Path, args: &[&str]) -> Result<Command, GitFailure> {
        let github = self
            .network_target(dir, args)
            .is_some_and(|target| is_github_https(&target));
        let token = if github { self.token() } else { None };
        if github && token.is_none() {
            return Err(GitFailure::new(FailureCause::Login, None, ""));
        }
        let mut env = self
            .env()
            .map_err(|e| GitFailure::new(FailureCause::Spawn, None, e.to_string()))?;
        match token {
            Some(token) => with_github_auth(&mut env, &token),
            None => {
                env.insert("GIT_TERMINAL_PROMPT".into(), "0".into());
            }
        }
        let mut full = vec!["-c", "credential.helper="];
        full.extend_from_slice(args);
        Ok(self.command(dir, &full, env))
    }

    /// 네트워크 git(push·fetch·clone·ls-remote) 과 출력 상한·시간 제한이 필요한 실행. 던지지 않고 결과를 돌려준다.
    /// 끊을 때 결과를 바로 낸다 — git 이 띄운 손자 프로세스(git-remote-https)가 파이프를 붙들면 닫힘은 영영 오지 않는다
    pub fn spawn(
        &self,
        dir: &Path,
        args: &[&str],
        opts: &SpawnOpts,
    ) -> Result<GitOutput, GitFailure> {
        let mut cmd = self.spawn_command(dir, args)?;
        let mut child = cmd
            .spawn()
            .map_err(|e| GitFailure::new(FailureCause::Spawn, None, e.to_string()))?;
        let deadline = Instant::now() + opts.timeout;
        let stdout: Shared = Arc::default();
        let stderr: Shared = Arc::default();
        let (tx, rx) = mpsc::channel();
        if let Some(pipe) = child.stdout.take() {
            drain(pipe, stdout.clone(), opts.cap, tx.clone());
        }
        if let Some(pipe) = child.stderr.take() {
            drain(pipe, stderr.clone(), OUTPUT_CAP, tx.clone());
        }
        drop(tx);
        let timed_out = |child: Child| {
            abandon(child);
            GitFailure::new(FailureCause::Timeout, None, lock(&stderr).text())
        };
        // 두 파이프가 닫힐 때까지
        loop {
            match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(()) => {}
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => return Err(timed_out(child)),
            }
        }
        // 파이프를 닫은 뒤 끝나기를 — 보통 바로다
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() >= deadline => return Err(timed_out(child)),
                Ok(None) => thread::sleep(Duration::from_millis(5)),
                Err(e) => {
                    abandon(child);
                    return Err(GitFailure::new(FailureCause::Spawn, None, e.to_string()));
                }
            }
        };
        let code = status.code();
        match code {
            Some(code) if opts.ok_codes.contains(&code) => {
                let out = lock(&stdout);
                Ok(GitOutput {
                    stdout: out.text(),
                    code,
                    truncated: out.truncated,
                })
            }
            _ => Err(GitFailure::new(
                FailureCause::Exit,
                code,
                lock(&stderr).text(),
            )),
        }
    }
}
