//! Claude CLI 를 stream-json 입력 모드로 켜 두고 control protocol 로 주고받는다(Agent SDK `query()` 가 하는 일을 직접).
//! 승인: CLI 의 can_use_tool → [`EngineEvent::Permission`] → [`ClaudeControl::respond`]. 답이 시간 안에 안 오면 거절(interrupt)한다.
//! 끄기: 입력을 닫고 잠깐 기다린 뒤 프로세스 묶음(unix: 프로세스 그룹)째 죽인다 — 도구가 띄운 손주까지.
//! ui-hangul-ignore: 개발자 주석

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::process::kill_tree;
use crate::protocol::{
    ControlResponseBody, Incoming, IncomingRequest, Outgoing, OutgoingRequest, PermissionResult,
    STREAM_ARGS, UserMessage, suggested_rule, tool_target,
};
use crate::stream::StreamParser;
use crate::{EngineError, EngineEvent};

/// 도구를 쓰기 전에 부르는 앱 훅 — 도구 이름을 받아 거절 사유(Some)나 통과(None)를 돌려준다.
/// 허용 규칙(사용자·보관함 settings)보다 먼저 돈다: can_use_tool 은 허용 규칙에 걸린 도구에는 오지 않는다
pub type PreToolUse = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// initialize 에 실어 보내는 PreToolUse 훅 id — CLI 는 hook_callback 에 이 id 를 실어 부른다
pub const PRE_TOOL_USE_HOOK: &str = "doki-pre-tool-use";

/// [`ClaudeControl::initialize`] 에 넘길 훅 묶음 — [`ClaudeOptions::pre_tool_use`] 를 쓸 때
pub fn pre_tool_use_hooks() -> Value {
    serde_json::json!({ "PreToolUse": [{ "hookCallbackIds": [PRE_TOOL_USE_HOOK] }] })
}

/// 입력을 닫은 뒤 CLI 가 스스로 끝나길 기다리는 시간
const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);
/// 오류 문구에 붙일 stderr 끝 줄 수
const STDERR_TAIL: usize = 20;

pub struct ClaudeOptions {
    /// CLI 실행 파일. Windows 에서 스크립트를 돌리면 `node` 를 주고 스크립트를 `args` 맨 앞에
    pub cli: PathBuf,
    pub cwd: PathBuf,
    /// [`STREAM_ARGS`] 앞에 붙는 인자(모델 등)
    pub args: Vec<String>,
    /// 부모 환경에 더할 값
    pub env: Vec<(String, String)>,
    /// 승인 질문에 답을 기다리는 시간 — 넘으면 거절하고 턴을 실패로 끝낸다
    pub permission_timeout: Duration,
    /// initialize·interrupt 같은 control 요청의 답을 기다리는 시간
    pub control_timeout: Duration,
    /// PreToolUse 훅 — initialize 에 [`pre_tool_use_hooks`] 를 실어야 CLI 가 부른다
    pub pre_tool_use: Option<PreToolUse>,
}

impl ClaudeOptions {
    pub fn new(cli: impl Into<PathBuf>, cwd: impl Into<PathBuf>) -> Self {
        Self {
            cli: cli.into(),
            cwd: cwd.into(),
            args: Vec::new(),
            env: Vec::new(),
            permission_timeout: Duration::from_secs(10 * 60),
            control_timeout: Duration::from_secs(30),
            pre_tool_use: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Decision {
    Allow,
    Deny { message: String },
}

struct Permission {
    input: Value,
    tool_use_id: Option<String>,
    timer: JoinHandle<()>,
}

struct Shared {
    stdin: tokio::sync::Mutex<Option<ChildStdin>>,
    events: mpsc::UnboundedSender<EngineEvent>,
    /// 앱이 건 control 요청 — request_id → 답을 기다리는 쪽
    pending: Mutex<HashMap<String, oneshot::Sender<ControlResponseBody>>>,
    /// CLI 가 물은 승인 — request_id 그대로 키로 둔다(답에 같은 id 를 실어야 CLI 가 짝을 찾는다)
    permissions: Mutex<HashMap<String, Permission>>,
    permission_timeout: Duration,
    pre_tool_use: Option<PreToolUse>,
    turn_open: AtomicBool,
    canceled: AtomicBool,
    closed: AtomicBool,
    stderr_tail: Mutex<VecDeque<String>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Shared {
    async fn write(&self, line: &impl Serialize) -> Result<(), EngineError> {
        let mut text = serde_json::to_string(line)?;
        text.push('\n');
        let mut guard = self.stdin.lock().await;
        let stdin = guard.as_mut().ok_or(EngineError::Closed)?;
        stdin
            .write_all(text.as_bytes())
            .await
            .map_err(EngineError::Io)?;
        stdin.flush().await.map_err(EngineError::Io)
    }

    fn emit(&self, event: EngineEvent) {
        // 받는 쪽이 사라졌으면 알릴 곳이 없다 — 세션은 계속 정리된다
        let _ = self.events.send(event);
    }

    async fn answer(&self, request_id: &str, result: PermissionResult) -> Result<(), EngineError> {
        let response = serde_json::to_value(result)?;
        self.write(&Outgoing::ControlResponse {
            response: ControlResponseBody::Success {
                request_id: request_id.to_string(),
                response,
            },
        })
        .await
    }

    fn stderr_text(&self) -> String {
        lock(&self.stderr_tail)
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    }
}

pub struct ClaudeControl {
    shared: Arc<Shared>,
    child: tokio::sync::Mutex<Option<Child>>,
    pid: Option<u32>,
    shut: AtomicBool,
    next_id: AtomicU64,
    control_timeout: Duration,
    reader: Mutex<Option<JoinHandle<()>>>,
}

impl ClaudeControl {
    /// CLI 를 띄운다 — tokio 런타임 안에서 불러야 한다. 이벤트는 돌려준 수신기로 온다
    pub fn spawn(
        options: ClaudeOptions,
    ) -> Result<(Self, mpsc::UnboundedReceiver<EngineEvent>), EngineError> {
        let mut cmd = Command::new(&options.cli);
        cmd.args(&options.args)
            .args(STREAM_ARGS)
            .current_dir(&options.cwd)
            .envs(options.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        // 제 프로세스 그룹의 우두머리로 띄운다 — 끌 때 도구가 띄운 손주까지 그룹째 죽인다
        #[cfg(unix)]
        cmd.process_group(0);
        let mut child = cmd.spawn().map_err(EngineError::Spawn)?;
        let pid = child.id();
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(EngineError::Closed);
        };
        let (events, rx) = mpsc::unbounded_channel();
        let shared = Arc::new(Shared {
            stdin: tokio::sync::Mutex::new(Some(stdin)),
            events,
            pending: Mutex::new(HashMap::new()),
            permissions: Mutex::new(HashMap::new()),
            permission_timeout: options.permission_timeout,
            pre_tool_use: options.pre_tool_use,
            turn_open: AtomicBool::new(false),
            canceled: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            stderr_tail: Mutex::new(VecDeque::new()),
        });
        tokio::spawn(keep_stderr(Arc::clone(&shared), stderr));
        let reader = tokio::spawn(read_loop(Arc::clone(&shared), stdout));
        Ok((
            Self {
                shared,
                child: tokio::sync::Mutex::new(Some(child)),
                pid,
                shut: AtomicBool::new(false),
                next_id: AtomicU64::new(1),
                control_timeout: options.control_timeout,
                reader: Mutex::new(Some(reader)),
            },
            rx,
        ))
    }

    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    /// 첫 요청 — CLI 가 슬래시 명령·모델 목록 등을 돌려준다. hooks 는 `{PreToolUse:[{matcher,hookCallbackIds}]}`
    pub async fn initialize(&self, hooks: Option<Value>) -> Result<Value, EngineError> {
        self.request("initialize", OutgoingRequest::Initialize { hooks })
            .await
    }

    /// CLI stderr 의 끝 몇 줄 — 시작 실패·멈춤의 원문
    pub fn stderr_tail(&self) -> String {
        self.shared.stderr_text()
    }

    /// 읽기가 끝났다(CLI 가 stdout 을 닫았다) — 다음 턴을 받을 수 없다
    pub fn is_closed(&self) -> bool {
        self.shared.closed.load(Ordering::SeqCst)
    }

    /// 권한 모드를 바꾼다 — default·acceptEdits·bypassPermissions
    pub async fn set_permission_mode(&self, mode: &str) -> Result<(), EngineError> {
        self.request(
            "set_permission_mode",
            OutgoingRequest::SetPermissionMode {
                mode: mode.to_string(),
            },
        )
        .await
        .map(|_| ())
    }

    /// 모델을 바꾼다 — None 은 CLI 기본 모델
    pub async fn set_model(&self, model: Option<&str>) -> Result<(), EngineError> {
        self.request(
            "set_model",
            OutgoingRequest::SetModel {
                model: model.map(str::to_string),
            },
        )
        .await
        .map(|_| ())
    }

    /// 사용자 질문 한 턴을 보낸다 — 진행은 이벤트로, 끝은 [`EngineEvent::Done`]
    pub async fn send_user(&self, text: &str) -> Result<(), EngineError> {
        self.send_user_content(Value::String(text.to_string()))
            .await
    }

    /// 글 대신 블록 배열(그림 + 글)을 보낸다 — 모양은 Anthropic 메시지 content 그대로
    pub async fn send_user_content(&self, content: Value) -> Result<(), EngineError> {
        self.shared.canceled.store(false, Ordering::SeqCst);
        self.shared.turn_open.store(true, Ordering::SeqCst);
        // 읽기가 이미 끝났으면 Done 을 낼 쪽이 없다 — 보내지 않는다(읽기는 closed 를 세운 뒤 turn_open 을 본다)
        if self.shared.closed.load(Ordering::SeqCst) {
            self.shared.turn_open.store(false, Ordering::SeqCst);
            return Err(EngineError::Closed);
        }
        let sent = self
            .shared
            .write(&Outgoing::User {
                message: UserMessage {
                    role: "user",
                    content,
                },
                parent_tool_use_id: None,
                session_id: String::new(),
            })
            .await;
        if sent.is_err() {
            self.shared.turn_open.store(false, Ordering::SeqCst);
        }
        sent
    }

    /// 승인 질문에 답한다. 묻지 않은(또는 이미 답한·거둬진) id 면 아무것도 쓰지 않고 오류 —
    /// 틀린 id 의 답은 CLI 가 짝을 못 찾아 버리므로 턴이 영영 멈춘다
    pub async fn respond(&self, id: &str, decision: Decision) -> Result<(), EngineError> {
        let permission = lock(&self.shared.permissions)
            .remove(id)
            .ok_or_else(|| EngineError::UnknownRequest(id.to_string()))?;
        permission.timer.abort();
        let result = match decision {
            Decision::Allow => PermissionResult::Allow {
                updated_input: permission.input,
                tool_use_id: permission.tool_use_id,
            },
            Decision::Deny { message } => PermissionResult::Deny {
                message,
                interrupt: false,
                tool_use_id: permission.tool_use_id,
            },
        };
        self.shared.answer(id, result).await
    }

    /// 도는 턴을 멈춘다(세션은 남는다) — 턴은 [`EngineEvent::Done`] `canceled: true` 로 끝난다
    pub async fn interrupt(&self) -> Result<(), EngineError> {
        let was = self.shared.canceled.swap(true, Ordering::SeqCst);
        let sent = self
            .request("interrupt", OutgoingRequest::Interrupt)
            .await
            .map(|_| ());
        // 멈추지 못했으면 턴은 계속 돈다 — 그 턴의 실패를 취소로 덮지 않게 되돌린다
        if sent.is_err() {
            self.shared.canceled.store(was, Ordering::SeqCst);
        }
        sent
    }

    /// 끈다: 입력을 닫고 [`SHUTDOWN_GRACE`] 만큼 CLI 가 stdout 을 닫길 기다린 뒤 그룹째 죽이고 회수한다.
    /// 돌아오면 CLI·손주가 남지 않는다
    pub async fn shutdown(&self) -> Result<(), EngineError> {
        self.shared.canceled.store(true, Ordering::SeqCst);
        // 가득 찬 파이프에 쓰다 막힌 쪽이 락을 쥐고 있으면 기다리지 않는다 — 아래에서 죽이면 그 쓰기도 풀린다
        if let Ok(mut stdin) = self.shared.stdin.try_lock() {
            stdin.take();
        }
        // stdout 이 닫혀야 읽기가 끝나고 Done 이 나간다 — CLI 가 스스로 끝나는 신호로 쓴다
        let reader = lock(&self.reader).take();
        if let Some(reader) = reader {
            let _ = tokio::time::timeout(SHUTDOWN_GRACE, reader).await;
        }
        let mut guard = self.child.lock().await;
        let Some(mut child) = guard.take() else {
            return Ok(());
        };
        // 회수(wait) 전에 죽인다 — 회수하지 않은 CLI 는 끝났어도 pid 를 쥐고 있어 그 그룹 번호가 다른 프로세스 것이 될 수 없다.
        // 회수한 뒤에 쏘면 pid 를 새로 받은 남의 프로세스 그룹을 죽일 수 있다
        kill_tree(self.pid);
        // 그룹 죽이기가 안 되는 곳(Windows)은 CLI 자신만이라도
        let _ = child.start_kill();
        self.shut.store(true, Ordering::SeqCst);
        child.wait().await.map_err(EngineError::Io)?;
        Ok(())
    }

    async fn request(&self, name: &str, request: OutgoingRequest) -> Result<Value, EngineError> {
        let id = format!("doki-{}", self.next_id.fetch_add(1, Ordering::SeqCst));
        let (tx, rx) = oneshot::channel();
        lock(&self.shared.pending).insert(id.clone(), tx);
        // 읽기가 이미 끝났으면 답이 올 수 없다 — 시간 초과까지 기다리지 않는다
        if self.shared.closed.load(Ordering::SeqCst) {
            lock(&self.shared.pending).remove(&id);
            return Err(EngineError::Closed);
        }
        let sent = self
            .shared
            .write(&Outgoing::ControlRequest {
                request_id: id.clone(),
                request,
            })
            .await;
        if let Err(e) = sent {
            lock(&self.shared.pending).remove(&id);
            return Err(e);
        }
        match tokio::time::timeout(self.control_timeout, rx).await {
            Err(_) => {
                lock(&self.shared.pending).remove(&id);
                Err(EngineError::Timeout(name.to_string(), self.control_timeout))
            }
            Ok(Err(_)) => Err(EngineError::Closed),
            Ok(Ok(ControlResponseBody::Success { response, .. })) => Ok(response),
            Ok(Ok(ControlResponseBody::Error { error, .. })) => Err(EngineError::Control(error)),
        }
    }
}

impl Drop for ClaudeControl {
    fn drop(&mut self) {
        // shutdown 없이 버려도 CLI·손주가 남지 않게. kill_on_drop 은 CLI 자신만 죽인다.
        // 회수(wait)는 shutdown 만 한다 — 그 전이면 CLI 가 이미 끝났어도 좀비로 pid 를 쥐고 있어 그룹 번호가 안전하다
        if !self.shut.load(Ordering::SeqCst) {
            kill_tree(self.pid);
        }
        if let Some(reader) = lock(&self.reader).take() {
            reader.abort();
        }
        // 승인 타이머가 Shared 를 붙들고 나중에 엉뚱한 오류를 내지 않게. 열린 턴은 취소로 닫는다(Done 은 꼭 한 번)
        for (_, p) in lock(&self.shared.permissions).drain() {
            p.timer.abort();
        }
        if self.shared.turn_open.swap(false, Ordering::SeqCst) {
            self.shared.emit(EngineEvent::Done {
                ok: false,
                canceled: true,
            });
        }
    }
}

async fn keep_stderr(shared: Arc<Shared>, stderr: impl AsyncRead + Unpin) {
    let mut lines = BufReader::new(stderr).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let mut tail = lock(&shared.stderr_tail);
        tail.push_back(line);
        if tail.len() > STDERR_TAIL {
            tail.pop_front();
        }
    }
}

async fn read_loop(shared: Arc<Shared>, stdout: impl AsyncRead + Unpin) {
    let mut reader = BufReader::new(stdout);
    let mut parser = StreamParser::new();
    let mut buf = Vec::new();
    let mut read_error = None;
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf).await {
            Ok(0) => break,
            Err(e) => {
                read_error = Some(e.to_string());
                break;
            }
            Ok(_) => {}
        }
        let line = String::from_utf8_lossy(&buf);
        let line = line.trim();
        match serde_json::from_str::<Incoming>(line) {
            Ok(message) => handle(&shared, &mut parser, line, message).await,
            Err(e) => malformed(&shared, line, &e).await,
        }
    }
    shared.closed.store(true, Ordering::SeqCst);
    // 기다리던 요청은 보낸 쪽이 사라져 Closed 로 끝난다
    lock(&shared.pending).clear();
    let mut detail = Vec::new();
    if let Some(e) = read_error {
        detail.push(format!("reading its output failed: {e}"));
    }
    let stderr = shared.stderr_text();
    if !stderr.is_empty() {
        detail.push(stderr);
    }
    finish_turn(&shared, true, || {
        let mut message = "the AI program exited before the turn finished".to_string();
        for d in detail {
            message.push('\n');
            message.push_str(&d);
        }
        message
    });
}

/// 턴을 닫는다 — 열린 턴이 있을 때만, 그래서 Done 은 턴마다 정확히 한 번이다(늦게 온·덧붙은 result 는 버린다).
/// 남은 승인 질문은 턴과 함께 버린다(타이머가 턴 밖에서 오류를 내지 않게)
fn finish_turn(shared: &Shared, is_error: bool, message: impl FnOnce() -> String) {
    if !shared.turn_open.swap(false, Ordering::SeqCst) {
        return;
    }
    for (_, p) in lock(&shared.permissions).drain() {
        p.timer.abort();
    }
    let canceled = shared.canceled.load(Ordering::SeqCst);
    if is_error && !canceled {
        shared.emit(EngineEvent::Error { message: message() });
    }
    shared.emit(EngineEvent::Done {
        ok: !is_error,
        canceled,
    });
}

/// [`Incoming`] 로 못 읽은 줄. JSON 이 아니면(경고 등) 건너뛴다. 아는 종류인데 모양이 틀리면 버리지 않는다 —
/// 버리면 control 요청은 답을 못 받아 CLI 가 기다리고, result 는 턴이 Done 없이 멈춘다
async fn malformed(shared: &Arc<Shared>, line: &str, error: &serde_json::Error) {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return;
    };
    match value.get("type").and_then(Value::as_str) {
        Some("control_request") => {
            if let Some(id) = value.get("request_id").and_then(Value::as_str) {
                reply_error(shared, id, format!("Malformed control request: {error}")).await;
            }
        }
        Some("result") => finish_turn(shared, true, || format!("unreadable result line: {error}")),
        _ => {}
    }
}

/// SDK 와 같은 오류 응답. 쓰기 실패는 CLI 쪽 파이프가 끊긴 것이라 곧 읽기가 끝나며 턴을 닫는다
async fn reply_error(shared: &Shared, request_id: &str, error: String) {
    let _ = shared
        .write(&Outgoing::ControlResponse {
            response: ControlResponseBody::Error {
                request_id: request_id.to_string(),
                error,
            },
        })
        .await;
}

/// 진행 줄(세션·모델·생각·도구·파일·압축·사용량)은 원샷과 같은 해석기로 읽는다
fn emit_parsed(shared: &Shared, parser: &mut StreamParser, line: &str) {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return;
    };
    for event in parser.parse_message(&value).events {
        shared.emit(event);
    }
}

async fn handle(shared: &Arc<Shared>, parser: &mut StreamParser, line: &str, message: Incoming) {
    match message {
        Incoming::ControlResponse { response } => {
            let waiter = lock(&shared.pending).remove(response.request_id());
            if let Some(tx) = waiter {
                let _ = tx.send(response);
            }
        }
        Incoming::ControlRequest {
            request_id,
            request,
        } => on_request(shared, request_id, request).await,
        // 승인 질문이 거둬졌다 — 화면에서 닫는 이벤트는 s15 채팅 세션에서 붙인다(지금은 respond 가 UnknownRequest)
        Incoming::ControlCancelRequest { request_id } => {
            if let Some(p) = lock(&shared.permissions).remove(&request_id) {
                p.timer.abort();
            }
        }
        Incoming::System { .. } | Incoming::Assistant { .. } => emit_parsed(shared, parser, line),
        Incoming::Result {
            is_error,
            result,
            errors,
        } => {
            // 사용량은 끝 알림보다 먼저
            emit_parsed(shared, parser, line);
            finish_turn(shared, is_error, || {
                let detail: Vec<String> = errors
                    .iter()
                    .map(|e| e.as_str().map_or_else(|| e.to_string(), str::to_string))
                    .collect();
                if detail.is_empty() {
                    result.unwrap_or_else(|| "the AI program reported a failed turn".into())
                } else {
                    detail.join("\n")
                }
            });
        }
        Incoming::Other => {}
    }
}

async fn on_request(shared: &Arc<Shared>, request_id: String, request: Value) {
    let subtype = request
        .get("subtype")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    match serde_json::from_value::<IncomingRequest>(request) {
        Ok(IncomingRequest::CanUseTool {
            tool_name,
            input,
            tool_use_id,
            permission_suggestions,
        }) => {
            let target = tool_target(&input);
            let rule = suggested_rule(permission_suggestions.as_ref(), &tool_name);
            let timer = tokio::spawn(permission_timeout(Arc::clone(shared), request_id.clone()));
            let replaced = lock(&shared.permissions).insert(
                request_id.clone(),
                Permission {
                    input,
                    tool_use_id,
                    timer,
                },
            );
            // 같은 id 를 다시 물으면 옛 타이머가 새 질문을 거절하지 않게
            if let Some(old) = replaced {
                old.timer.abort();
            }
            shared.emit(EngineEvent::Permission {
                id: request_id,
                tool: tool_name,
                target,
                rule,
            });
        }
        Ok(IncomingRequest::HookCallback { callback_id, input }) => {
            let hook = shared
                .pre_tool_use
                .as_ref()
                .filter(|_| callback_id == PRE_TOOL_USE_HOOK);
            let Some(hook) = hook else {
                let error = format!("No hook callback found for ID: {callback_id}");
                return reply_error(shared, &request_id, error).await;
            };
            let response = pre_tool_use_answer(hook, &input);
            // 쓰기 실패는 CLI 쪽 파이프가 끊긴 것 — 곧 읽기가 끝나며 턴을 닫는다
            let _ = shared
                .write(&Outgoing::ControlResponse {
                    response: ControlResponseBody::Success {
                        request_id,
                        response,
                    },
                })
                .await;
        }
        // 모르는 요청 — SDK 처럼 같은 id 로 오류를 돌려줘 CLI 가 기다리지 않게 한다. 아는 요청인데 모양이 틀린 것도 오류로
        Err(e) => {
            let error = if subtype == "can_use_tool" || subtype == "hook_callback" {
                format!("Malformed control request {subtype}: {e}")
            } else {
                format!("Unsupported control request subtype: {subtype}")
            };
            reply_error(shared, &request_id, error).await;
        }
    }
}

/// PreToolUse 훅의 답 — 거절이면 sdk HookJSONOutput 의 hookSpecificOutput, 아니면 `{}`(그대로 진행)
fn pre_tool_use_answer(hook: &PreToolUse, input: &Value) -> Value {
    if input.get("hook_event_name").and_then(Value::as_str) != Some("PreToolUse") {
        return serde_json::json!({});
    }
    let tool = input.get("tool_name").and_then(Value::as_str).unwrap_or("");
    match hook(tool) {
        None => serde_json::json!({}),
        Some(reason) => serde_json::json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": reason,
            }
        }),
    }
}

async fn permission_timeout(shared: Arc<Shared>, request_id: String) {
    tokio::time::sleep(shared.permission_timeout).await;
    let Some(permission) = lock(&shared.permissions).remove(&request_id) else {
        return;
    };
    let message = format!(
        "No answer to the permission request within {:?}",
        shared.permission_timeout
    );
    shared.emit(EngineEvent::Error {
        message: message.clone(),
    });
    let _ = shared
        .answer(
            &request_id,
            PermissionResult::Deny {
                message,
                interrupt: true,
                tool_use_id: permission.tool_use_id,
            },
        )
        .await;
}
