//! 크기로 회전하는 기록 파일과 로거(Electron 판 log-file.ts·logger.ts·install.ts).
//! 줄 형식: "<ISO 시각> [level] [scope] message" — 사람이 읽고 grep 하기 쉬운 한 줄. 모든 줄은 쓰기 전에 가린다.
//! main.log 가 상한을 넘으면 main.1.log … main.<keep>.log 로 밀린다. 쓰기가 실패하면 잠시 쉬었다 다시 시도하고,
//! 쉬는 동안 버린 줄 수는 다시 쓸 때 남긴다. ui-hangul-ignore: 주석

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use crate::redact::{redact, redact_window, take_chars};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Debug = 0,
    Info = 1,
    Warn = 2,
    Error = 3,
    Fatal = 4,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Self::Debug => "debug",
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
            Self::Fatal => "fatal",
        }
    }

    fn from_rank(rank: u8) -> Self {
        match rank {
            0 => Self::Debug,
            1 => Self::Info,
            2 => Self::Warn,
            3 => Self::Error,
            _ => Self::Fatal,
        }
    }
}

/// 기록 파일 하나의 상한과 남길 옛 파일 수(Electron 판과 같다)
pub const MAX_BYTES: u64 = 5 * 1024 * 1024;
pub const KEEP: usize = 3;
/// 쓰기가 실패한 뒤 다시 시도할 때까지
const RETRY: Duration = Duration::from_secs(30);

/// ISO 8601 UTC 밀리초 — Electron 판 toISOString 과 같은 모양
pub fn now_iso() -> String {
    format!("{:.3}", jiff::Timestamp::now())
}

#[derive(Default)]
struct FileState {
    /// 지금 파일 크기 — 처음 쓸 때(와 실패 뒤) 다시 센다
    size: Option<u64>,
    paused_until: Option<Instant>,
    dropped: u64,
    reported: bool,
}

pub struct LogFile {
    dir: PathBuf,
    name: String,
    max_bytes: u64,
    keep: usize,
    state: Mutex<FileState>,
}

fn is_missing(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::NotFound
}

impl LogFile {
    pub fn new(dir: impl Into<PathBuf>, name: &str, max_bytes: u64, keep: usize) -> Self {
        Self {
            dir: dir.into(),
            name: name.to_string(),
            max_bytes,
            keep: keep.max(1),
            state: Mutex::default(),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path(&self, n: usize) -> PathBuf {
        if n == 0 {
            self.dir.join(format!("{}.log", self.name))
        } else {
            self.dir.join(format!("{}.{n}.log", self.name))
        }
    }

    fn rotating(&self) -> PathBuf {
        self.dir.join(format!("{}.rotating.log", self.name))
    }

    /// 지금 쓰는 파일과 옛 파일 — 새것부터. 돌리다 멈춘 .rotating 파일이 맨 뒤
    pub fn files(&self) -> Vec<PathBuf> {
        (0..=self.keep)
            .map(|n| self.path(n))
            .chain([self.rotating()])
            .collect()
    }

    /// 지금 쓰기를 쉬고 있으면 그 사이 버린 줄 수
    pub fn dropped(&self) -> u64 {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .dropped
    }

    /// 한 줄을 붙인다 — 실패하면 잠시 쉬고, 쉬는 동안 온 줄은 세기만 한다
    pub fn write(&self, line: &str) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(until) = state.paused_until {
            if Instant::now() < until {
                state.dropped += 1;
                return;
            }
            state.paused_until = None;
        }
        let mut chunk = String::new();
        if state.dropped > 0 {
            chunk.push_str(&format!(
                "{} [warn] [log] {} lines dropped while the log file was unavailable\n",
                now_iso(),
                state.dropped
            ));
        }
        chunk.push_str(line);
        chunk.push('\n');
        match self.append(&mut state, &chunk) {
            Ok(()) => state.dropped = 0,
            Err(err) => {
                state.dropped += 1;
                state.paused_until = Some(Instant::now() + RETRY);
                state.size = None;
                if !state.reported {
                    state.reported = true;
                    eprintln!("[doki] log file unavailable: {err}");
                }
            }
        }
    }

    fn append(&self, state: &mut FileState, chunk: &str) -> io::Result<()> {
        if state.size.is_none() {
            create_private_dir(&self.dir)?;
            state.size = Some(match fs::metadata(self.path(0)) {
                Ok(meta) => meta.len(),
                Err(err) if is_missing(&err) => 0,
                Err(err) => return Err(err),
            });
        }
        let bytes = chunk.len() as u64;
        let size = state.size.unwrap_or(0);
        if size > 0 && size + bytes > self.max_bytes {
            self.rotate(state);
        }
        let mut file = open_private_append(&self.path(0))?;
        file.write_all(chunk.as_bytes())?;
        state.size = Some(state.size.unwrap_or(0) + bytes);
        Ok(())
    }

    /// 지금 파일부터 옆 이름으로 옮겨 본다 — 잠겨서 못 옮기면 옛 칸은 건드리지 않고 그대로 이어 쓴다
    fn rotate(&self, state: &mut FileState) {
        let moving = self.rotating();
        if let Err(err) = fs::rename(self.path(0), &moving) {
            if is_missing(&err) {
                state.size = Some(0);
            }
            return;
        }
        // 맨 끝 칸을 못 지우면 아래 rename 이 그 칸을 덮어쓴다
        let _ = fs::remove_file(self.path(self.keep));
        for n in (1..self.keep).rev() {
            // 빈 칸이거나 잠긴 칸 — 그 칸은 건너뛴다
            let _ = fs::rename(self.path(n), self.path(n + 1));
        }
        // 옮겨 둔 파일은 .rotating 이름으로 남을 수 있다 — 지금 파일은 새로 시작한다
        let _ = fs::rename(&moving, self.path(1));
        state.size = Some(0);
    }
}

fn create_private_dir(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)
}

fn open_private_append(path: &Path) -> io::Result<fs::File> {
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

/// 기록 한 곳 — 줄을 만들어 가리고 파일에 붙인다. 레벨은 개발자 모드가 debug 로 내린다
pub struct Logger {
    file: LogFile,
    min: AtomicU8,
    home: Option<String>,
}

impl Logger {
    pub fn new(file: LogFile, home: Option<String>) -> Self {
        Self {
            file,
            min: AtomicU8::new(Level::Info as u8),
            home: home.filter(|h| h.chars().count() > 1),
        }
    }

    pub fn file(&self) -> &LogFile {
        &self.file
    }

    pub fn home(&self) -> Option<&str> {
        self.home.as_deref()
    }

    pub fn set_level(&self, level: Level) {
        self.min.store(level as u8, Ordering::SeqCst);
    }

    pub fn level(&self) -> Level {
        Level::from_rank(self.min.load(Ordering::SeqCst))
    }

    /// 파일에 갈 한 줄 — 상한 뒤는 자르고 가린다
    pub fn line(&self, level: Level, scope: &str, message: &str) -> String {
        let message = take_chars(message, redact_window());
        redact(
            &format!("{} [{}] [{scope}] {message}", now_iso(), level.name()),
            self.home.as_deref(),
        )
    }

    pub fn log(&self, level: Level, scope: &str, message: &str) {
        if level == Level::Fatal || level >= self.level() {
            self.file.write(&self.line(level, scope, message));
        }
    }

    pub fn debug(&self, scope: &str, message: &str) {
        self.log(Level::Debug, scope, message);
    }

    pub fn info(&self, scope: &str, message: &str) {
        self.log(Level::Info, scope, message);
    }

    pub fn warn(&self, scope: &str, message: &str) {
        self.log(Level::Warn, scope, message);
    }

    pub fn error(&self, scope: &str, message: &str) {
        self.log(Level::Error, scope, message);
    }

    pub fn fatal(&self, scope: &str, message: &str) {
        self.log(Level::Fatal, scope, message);
    }
}

static INSTALLED: OnceLock<Arc<Logger>> = OnceLock::new();

/// 앱이 한 번 — 크레이트·앱 어디서든 log 로 같은 파일에 쓴다. 두 번째 부름은 처음 것을 그대로 둔다
pub fn install(logger: Arc<Logger>) -> Arc<Logger> {
    Arc::clone(INSTALLED.get_or_init(|| logger))
}

pub fn installed() -> Option<&'static Arc<Logger>> {
    INSTALLED.get()
}

/// 설치된 로거에 한 줄 — 설치 전(테스트·도구)이면 아무것도 하지 않는다
pub fn log(level: Level, scope: &str, message: &str) {
    if let Some(logger) = installed() {
        logger.log(level, scope, message);
    }
}
