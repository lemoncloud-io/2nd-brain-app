//! 한 번 돌고 끝나는 CLI 실행 — 위키화·점검·위키 초안·선택 영역 고치기(Electron 판 `cli-process.ts`·`claude-engine.ts`).
//! 보관함 lock(위키화만), 프로세스 묶음 spawn·취소, stdin 프롬프트, JSONL 줄 해석, 시간 상한, 실패 판정.
//! 엔진마다 다른 것(인자·줄 해석)만 [`OneShotSpec`] 으로 받는다. ui-hangul-ignore: 개발자 주석

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use crate::mcp::{McpServer, claude_mcp_args};
use crate::process::{is_alive, kill_tree};
use crate::stream::{Parsed, ResultLine, StreamParser};
use crate::{EngineEvent, FailReason};

/// job spec 의 lock 경로와 같다(vault-ingest-agent.md § 절차 2)
pub const INGEST_LOCK: [&str; 2] = [".locks", "vault-ingest.lock"];
/// 전체 상한 — 네트워크가 끊기면 CLI 가 끝나지 않는다(git 과 같은 자)
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// 실패 문구에 붙일 stderr 끝(글자 수)
const STDERR_TAIL: usize = 2000;
/// 막 만들어져 pid 가 아직 안 적힌 lock 은 이만큼 주인이 있는 것으로 본다(만들기와 쓰기 사이 틈)
const LOCK_WRITE_GRACE: Duration = Duration::from_secs(5);
/// 끝난 CLI 의 손주가 stderr 를 쥐고 있어도 이만큼만 기다린다
const STDERR_GRACE: Duration = Duration::from_secs(1);

pub fn ingest_lock(vault: &Path) -> PathBuf {
    INGEST_LOCK
        .iter()
        .fold(vault.to_path_buf(), |p, s| p.join(s))
}

/// 줄 해석기 — 실행마다 새로 만든다(같이 돌던 다른 실행의 모델 이름이 섞이면 안 된다)
pub trait LineParser: Send {
    fn parse_line(&mut self, line: &str) -> Parsed;
}

impl LineParser for StreamParser {
    fn parse_line(&mut self, line: &str) -> Parsed {
        StreamParser::parse_line(self, line)
    }
}

pub type ArgsFn = Box<dyn Fn(&Path) -> Vec<String> + Send + Sync>;

/// 보관함과 무관한 인자
pub fn fixed_args(args: Vec<String>) -> ArgsFn {
    Box::new(move |_| args.clone())
}

pub struct OneShotSpec {
    /// 오류 원문에 쓰는 CLI 이름
    pub name: String,
    pub cli: PathBuf,
    /// 보관함 경로를 받아 인자를 만든다(codex 는 `-C <보관함>`·`--add-dir <보관함>/.git`)
    pub args: ArgsFn,
    /// 자식 환경 전부 — None 이면 부모 환경을 물려받는다
    pub env: Option<Vec<(String, String)>>,
    /// 보관함 쓰기 실행(위키화)만 lock 을 잡는다
    pub lock: bool,
    pub timeout: Duration,
    /// 결과 줄 없이 정상 종료했을 때의 원문
    pub no_result_message: String,
    pub parser: fn() -> Box<dyn LineParser>,
}

pub struct Job {
    pub vault_dir: PathBuf,
    pub prompt: String,
}

/// 실행 하나 — 시작 전에 온 취소도 기억해 CLI 를 띄우지 않는다
pub struct OneShot {
    spec: OneShotSpec,
    canceled: AtomicBool,
    pid: Mutex<Option<u32>>,
}

/// lock 을 쥔 동안 — 실행이 어떻게 끝나든(소비자가 중간에 버려도) 푼다
struct LockGuard(PathBuf);

impl Drop for LockGuard {
    fn drop(&mut self) {
        if let Err(err) = fs::remove_file(&self.0)
            && err.kind() != io::ErrorKind::NotFound
        {
            eprintln!(
                "[doki] vault-ingest lock release failed {}: {err}",
                self.0.display()
            );
        }
    }
}

fn lock_owner(lock: &Path) -> Option<u32> {
    fs::read_to_string(lock)
        .ok()?
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|p| *p > 0)
}

fn just_created(lock: &Path) -> bool {
    fs::metadata(lock)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < LOCK_WRITE_GRACE)
}

/// lock 에 앱 pid 를 적는다. 주인이 죽은 lock(앱 비정상 종료)은 회수하고, 살아 있으면 거절한다
fn acquire_lock(lock: &Path) -> io::Result<Option<LockGuard>> {
    if let Some(parent) = lock.parent() {
        fs::create_dir_all(parent)?;
    }
    for _ in 0..2 {
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(lock)
        {
            Ok(mut file) => {
                writeln!(file, "{}", std::process::id())?;
                return Ok(Some(LockGuard(lock.to_path_buf())));
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err),
        }
        match lock_owner(lock) {
            Some(owner) if is_alive(owner) => return Ok(None),
            None if just_created(lock) => return Ok(None),
            _ => {}
        }
        let _ = fs::remove_file(lock);
    }
    Ok(None)
}

/// 띄운 CLI — 회수(wait)하기 전에 버려지면 묶음째 끝낸다(kill_on_drop 은 CLI 자신만 죽인다)
struct Spawned {
    pid: Option<u32>,
    reaped: bool,
}

impl Drop for Spawned {
    fn drop(&mut self) {
        if !self.reaped {
            kill_tree(self.pid);
        }
    }
}

impl OneShot {
    pub fn new(spec: OneShotSpec) -> Self {
        Self {
            spec,
            canceled: AtomicBool::new(false),
            pid: Mutex::new(None),
        }
    }

    pub fn spec(&self) -> &OneShotSpec {
        &self.spec
    }

    /// 취소 — 돌고 있으면 CLI 와 그 자식까지 끝낸다. 실행은 `Done { canceled: true }` 로 끝난다
    pub fn cancel(&self) {
        self.canceled.store(true, Ordering::SeqCst);
        let pid = *self.pid.lock().unwrap_or_else(PoisonError::into_inner);
        kill_tree(pid);
    }

    fn fail(emit: &mut (dyn FnMut(EngineEvent) + Send), reason: FailReason, detail: String) {
        emit(EngineEvent::Fail { reason, detail });
        emit(EngineEvent::Done {
            ok: false,
            canceled: false,
        });
    }

    /// 한 번 돈다 — 진행은 `emit` 으로, 마지막은 언제나 `Done` 하나
    pub async fn run(&self, job: &Job, emit: &mut (dyn FnMut(EngineEvent) + Send)) {
        let _lock = if self.spec.lock {
            match acquire_lock(&ingest_lock(&job.vault_dir)) {
                Ok(Some(guard)) => Some(guard),
                Ok(None) => {
                    return Self::fail(emit, FailReason::IngestRunning, String::new());
                }
                Err(err) => return Self::fail(emit, FailReason::Engine, err.to_string()),
            }
        } else {
            None
        };
        if self.canceled.load(Ordering::SeqCst) {
            return emit(EngineEvent::Done {
                ok: false,
                canceled: true,
            });
        }
        self.run_cli(job, emit).await;
    }

    async fn run_cli(&self, job: &Job, emit: &mut (dyn FnMut(EngineEvent) + Send)) {
        let spec = &self.spec;
        let mut cmd = Command::new(&spec.cli);
        cmd.args((spec.args)(&job.vault_dir))
            .current_dir(&job.vault_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(env) = &spec.env {
            cmd.env_clear().envs(env.iter().map(|(k, v)| (k, v)));
        }
        // 묶음의 우두머리로 띄운다 — 취소 때 CLI 가 띄운 하위 프로세스까지 그룹째 끝낸다
        #[cfg(unix)]
        cmd.process_group(0);
        // Windows 의 새 콘솔 창을 띄우지 않는다
        #[cfg(windows)]
        cmd.creation_flags(crate::process::CREATE_NO_WINDOW);
        let mut child = match cmd.spawn() {
            Ok(child) => child,
            Err(err) => return Self::fail(emit, FailReason::Engine, err.to_string()),
        };
        let mut spawned = Spawned {
            pid: child.id(),
            reaped: false,
        };
        *self.pid.lock().unwrap_or_else(PoisonError::into_inner) = spawned.pid;
        // 띄우는 사이에 온 취소
        if self.canceled.load(Ordering::SeqCst) {
            kill_tree(spawned.pid);
        }
        // 프롬프트는 argv 대신 stdin 으로 — Windows 명령줄 상한(32,767자) 회피. stdin 을 안 읽는 자식의 EPIPE 는 무시한다
        if let Some(mut stdin) = child.stdin.take() {
            let prompt = job.prompt.clone();
            tokio::spawn(async move {
                let _ = stdin.write_all(prompt.as_bytes()).await;
                let _ = stdin.shutdown().await;
            });
        }
        let stderr_task = child.stderr.take().map(|mut stderr| {
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let _ = stderr.read_to_end(&mut buf).await;
                let text = String::from_utf8_lossy(&buf).into_owned();
                let skip = text.chars().count().saturating_sub(STDERR_TAIL);
                text.chars().skip(skip).collect::<String>()
            })
        });
        let mut result: Option<ResultLine> = None;
        let mut parser = (spec.parser)();
        let read = async {
            let Some(stdout) = child.stdout.take() else {
                return;
            };
            let mut reader = BufReader::new(stdout);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                // 청크 경계에서 잘린 줄은 줄바꿈까지 이어 붙는다
                match reader.read_until(b'\n', &mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                let line = String::from_utf8_lossy(&buf);
                let line = line.trim_end_matches(['\n', '\r']);
                if line.trim().is_empty() {
                    continue;
                }
                let parsed = parser.parse_line(line);
                if parsed.result.is_some() {
                    result = parsed.result;
                }
                for event in parsed.events {
                    emit(event);
                }
            }
        };
        let timed_out = tokio::time::timeout(spec.timeout, read).await.is_err();
        if timed_out {
            // 회수 전에 죽인다 — 회수한 뒤의 그룹 번호는 남의 것일 수 있다
            kill_tree(spawned.pid);
            let _ = child.start_kill();
        }
        let status = child.wait().await;
        spawned.reaped = true;
        *self.pid.lock().unwrap_or_else(PoisonError::into_inner) = None;
        let stderr = match stderr_task {
            Some(task) => tokio::time::timeout(STDERR_GRACE, task)
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default(),
            None => String::new(),
        };
        if timed_out {
            return Self::fail(emit, FailReason::TimedOut, String::new());
        }
        if self.canceled.load(Ordering::SeqCst) {
            return emit(EngineEvent::Done {
                ok: false,
                canceled: true,
            });
        }
        let failure = match (&status, &result) {
            (Err(err), _) => Some((FailReason::Engine, err.to_string())),
            // CLI 가 실패 사유를 보고했으면 exit code 보다 그 문구가 낫다
            (_, Some(r)) if !r.ok => Some((FailReason::Engine, r.message.clone())),
            (Ok(s), _) if !s.success() => {
                let code = s
                    .code()
                    .map_or_else(|| "null".to_string(), |c| c.to_string());
                let stderr = stderr.trim();
                let tail = if stderr.is_empty() {
                    String::new()
                } else {
                    format!(" — {stderr}")
                };
                Some((
                    FailReason::Engine,
                    format!("{} exit {code}{tail}", spec.name),
                ))
            }
            (_, None) => Some((FailReason::NotFinished, spec.no_result_message.clone())),
            _ => None,
        };
        match failure {
            Some((reason, detail)) => Self::fail(emit, reason, detail),
            None => emit(EngineEvent::Done {
                ok: true,
                canceled: false,
            }),
        }
    }
}

/// 원샷 프로필 — ingest 는 쓰기 도구와 acceptEdits, 나머지는 읽기 전용이고 웹 도구가 없다.
/// draft 는 query 와 같은 읽기 전용에 쓰는 중인 글을 조각으로 흘린다(위키 초안 과정 보기)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    Ingest,
    Query,
    Lint,
    Draft,
}

const READONLY_ARGS: [&str; 4] = [
    "--allowedTools",
    "Read,Glob,Grep",
    "--disallowedTools",
    "Write,Edit,MultiEdit,NotebookEdit,Bash",
];
// 검증(vault_verify.py)은 에이전트가 돌리지 않는다 — 앱이 승인 확정 때 검증한다
const INGEST_ARGS: [&str; 6] = [
    "--permission-mode",
    "acceptEdits",
    "--allowedTools",
    "Read,Write,Edit,Glob,Grep,Bash(git:*)",
    "--disallowedTools",
    "Bash(git push:*),Bash(git merge:*)",
];
const BASE_ARGS: [&str; 3] = ["--output-format", "stream-json", "--verbose"];
/// 조각 출력 — `stream_event` 줄로 온다(`--print` + stream-json 에서만)
const PARTIAL_ARG: &str = "--include-partial-messages";
/// 보관함의 설정만 읽는다 — 사용자 PC 의 설정이 위키화·점검·읽기 전용 답에 섞이지 않게
const VAULT_SETTINGS: [&str; 2] = ["--setting-sources", "project"];

fn owned(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| (*a).to_string()).collect()
}

/// `claude -p` 인자 — 모델 이름 검증은 부르는 쪽(설정 정규화)이 한다
pub fn claude_args(profile: Profile, model: Option<&str>, mcp: &[McpServer]) -> Vec<String> {
    let profile_args = match profile {
        Profile::Ingest => owned(&INGEST_ARGS),
        Profile::Query | Profile::Lint | Profile::Draft => owned(&READONLY_ARGS),
    };
    let mut args = vec!["-p".to_string()];
    args.extend(owned(&BASE_ARGS));
    if profile == Profile::Draft {
        args.push(PARTIAL_ARG.to_string());
    }
    args.extend(owned(&VAULT_SETTINGS));
    args.extend(claude_mcp_args(mcp, &profile_args));
    if let Some(model) = model {
        args.extend(["--model".to_string(), model.to_string()]);
    }
    args
}

fn claude_parser() -> Box<dyn LineParser> {
    Box::new(StreamParser::new())
}

/// Claude CLI 원샷 — 보관함 lock 은 ingest 프로필만 잡는다(query 는 위키화 중에도 읽기 전용으로 돈다)
pub fn claude_oneshot(
    cli: PathBuf,
    profile: Profile,
    model: Option<&str>,
    mcp: &[McpServer],
    env: Option<Vec<(String, String)>>,
) -> OneShot {
    OneShot::new(OneShotSpec {
        name: "claude".into(),
        cli,
        args: fixed_args(claude_args(profile, model, mcp)),
        env,
        lock: profile == Profile::Ingest,
        timeout: DEFAULT_TIMEOUT,
        no_result_message: "claude ended without a result line".into(),
        parser: claude_parser,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_text_flag_rides_only_the_draft_profile() {
        let flag = "--include-partial-messages".to_string();
        assert!(claude_args(Profile::Draft, None, &[]).contains(&flag));
        for profile in [Profile::Ingest, Profile::Query, Profile::Lint] {
            assert!(
                !claude_args(profile, None, &[]).contains(&flag),
                "{profile:?}"
            );
        }
        // 초안은 읽기 전용 그대로 — 플래그 하나만 다르다
        let draft: Vec<String> = claude_args(Profile::Draft, None, &[])
            .into_iter()
            .filter(|a| *a != flag)
            .collect();
        assert_eq!(draft, claude_args(Profile::Query, None, &[]));
    }
}
