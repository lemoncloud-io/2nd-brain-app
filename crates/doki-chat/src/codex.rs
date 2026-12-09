//! Codex 채팅 세션 — `codex app-server` 하나를 대화 내내 켜 두고 thread 하나에 턴을 보낸다(Electron 판 `codex-session.ts`).
//! 줄 모양은 JSON-RPC 와 같되 `jsonrpc` 필드가 없다: 요청 `{id, method, params}` · 응답 `{id, result|error}` · 알림 `{method, params}`.
//! 실측(codex-cli 0.163.0, 2026-10-23): initialize 약 0.3초 · thread/start 약 2초 · 없는 thread 의 resume 은
//! `-32600 no rollout found for thread id …`. 승인은 묻지 않는다(approvalPolicy never) — 범위는 턴마다 정하는 sandbox 가 지킨다.
//!
//! ui-hangul-ignore: 개발자 주석

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use base64::Engine as _;
use doki_engine::codex::error_text;
use doki_engine::mcp::codex_mcp_args;
use doki_engine::process::kill_tree;
use doki_engine::{EngineEvent, FailReason};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::runtime::Handle;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::sync::{OnceCell, oneshot};
use tokio::task::JoinHandle;

use crate::service::session_expired;
use crate::session::{BoxFuture, ChatSession, ChatSkill, SessionSpec, SessionTurn};
use crate::types::ChatImage;

const STDERR_TAIL: usize = 2000;
/// 프로세스가 끝난 뒤 남은 줄을 읽는 시간
const EXIT_DRAIN: Duration = Duration::from_millis(200);
const START_STALLED: &str = "codex did not answer the start request";
const NO_THREAD_ID: &str = "codex returned no thread id";

#[derive(Debug, Clone, Copy)]
pub struct CodexSessionOptions {
    /// 턴 하나가 아무 알림 없이 이만큼 지나면 멈춘다
    pub turn_timeout: Duration,
    /// initialize·thread 열기가 이만큼 답이 없으면 끈다 — 실측 thread/start 약 2초, 느린 MCP 서버까지 넉넉히
    pub start_timeout: Duration,
    /// 멈추라고 한 뒤 이만큼 지나도 턴이 안 끝나면 프로세스째 끈다
    pub interrupt_grace: Duration,
}

impl Default for CodexSessionOptions {
    fn default() -> Self {
        Self {
            turn_timeout: Duration::from_secs(10 * 60),
            start_timeout: Duration::from_secs(60),
            interrupt_grace: Duration::from_secs(10),
        }
    }
}

/// 세션 CLI 인자 — 웹 검색은 채팅에서 켠다. 사용자 `~/.codex` 설정은 그대로 읽는다
pub fn codex_session_args(spec: &SessionSpec) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "app-server".into(),
        "-c".into(),
        "web_search=\"live\"".into(),
    ];
    if let Some(effort) = &spec.effort {
        args.extend(["-c".into(), format!("model_reasoning_effort=\"{effort}\"")]);
    }
    args.extend(codex_mcp_args(&spec.mcp));
    args
}

/// thread 를 열 때의 sandbox 이름
pub fn thread_sandbox(readonly: bool) -> &'static str {
    if readonly {
        "read-only"
    } else {
        "workspace-write"
    }
}

/// 턴마다 보내는 sandbox — 노트 쓰기는 보관함 안만 쓰고, 읽기 전용 턴(위키화 중·곁일)은 읽기만
pub fn sandbox_policy(readonly: bool, vault: &Path) -> Value {
    if readonly {
        json!({"type": "readOnly", "networkAccess": false})
    } else {
        json!({
            "type": "workspaceWrite",
            "writableRoots": [vault],
            "networkAccess": false,
            "excludeTmpdirEnvVar": false,
            "excludeSlashTmp": false
        })
    }
}

/// 응답 한 줄 — error 가 있으면 실패(result 가 같이 와도). 둘 다 없으면 빈 성공
pub fn rpc_reply(message: &Value) -> Result<Value, String> {
    if let Some(error) = message.get("error").filter(|e| !e.is_null()) {
        let text = error
            .get("message")
            .and_then(Value::as_str)
            .filter(|m| !m.is_empty())
            .unwrap_or("codex request failed");
        return Err(text.to_string());
    }
    Ok(message.get("result").cloned().unwrap_or(Value::Null))
}

fn ext_of(media_type: &str) -> &'static str {
    match media_type {
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        _ => "png",
    }
}

fn text_of<'a>(value: &'a Value, pointer: &str) -> &'a str {
    value.pointer(pointer).and_then(Value::as_str).unwrap_or("")
}

struct Turn {
    id: u64,
    tx: UnboundedSender<EngineEvent>,
    /// codex 가 준 turn id
    rpc_id: Option<String>,
    canceled: bool,
    timed_out: bool,
    /// 이 턴에 오류를 이미 알렸다 — 실패한 turn/completed 가 같은 사유를 다시 싣는다
    errored: bool,
    timer: Option<JoinHandle<()>>,
    /// 타이머를 걸 때마다 올린다 — 이미 깨어 잠금을 기다리던 옛 타이머가 새로 건 시간을 넘었다고 보지 않게
    timer_seq: u64,
    /// turn/start(압축이면 thread/compact/start)를 보냈다 — 그 전에 멈추면 보낼 것 없이 끝낸다
    sent: bool,
    /// turn/interrupt 를 보냈다 — 한 번만
    interrupt_sent: bool,
    /// `/compact` 턴 — 압축 알림만 오고 turn 알림이 없을 수 있다
    compact: bool,
    /// 압축을 이미 알렸다 — thread/compacted 와 contextCompaction item 이 둘 다 올 수 있다
    compacted: bool,
    /// 이 턴의 그림 파일 — 턴이 끝나면 지운다
    image_dir: Option<PathBuf>,
    /// 마지막으로 글을 흘린 답 메시지 item — 다른 item 의 글이 이어지면 문단을 나눈다
    text_item: Option<String>,
}

type Waiting = HashMap<u64, oneshot::Sender<Result<Value, String>>>;

#[derive(Default)]
struct State {
    current: Option<Turn>,
    next_turn: u64,
    alive: bool,
    closed: bool,
    initialized: bool,
    thread_id: Option<String>,
    /// 이어 붙일 앞 thread — 사라졌다는 답을 받으면 버리고 새 thread 를 연다
    resume_id: Option<String>,
    next_rpc: u64,
    waiting: Waiting,
    stderr: String,
}

struct Inner {
    state: Mutex<State>,
    stdin: tokio::sync::Mutex<Option<ChildStdin>>,
    pid: Option<u32>,
    spawn_error: Option<String>,
    init: OnceCell<Result<(), String>>,
    /// 여는 중인 thread — 두 턴이 thread 를 두 번 열지 않게
    opening: tokio::sync::Mutex<()>,
    vault: PathBuf,
    system: String,
    model: Option<String>,
    options: CodexSessionOptions,
    runtime: Handle,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct CodexSession {
    inner: Arc<Inner>,
}

/// 세션을 연다 — codex app-server 를 바로 띄우고 초기화는 첫 턴에서 한다. tokio 런타임 안에서 불러야 한다
pub fn open_codex_session(spec: SessionSpec, options: CodexSessionOptions) -> Arc<dyn ChatSession> {
    let mut cmd = Command::new(&spec.cli);
    cmd.args(codex_session_args(&spec))
        .current_dir(&spec.vault_dir)
        .envs(spec.env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    // 제 프로세스 그룹의 우두머리로 — 끌 때 MCP 서버 손주까지 그룹째
    #[cfg(unix)]
    cmd.process_group(0);
    let (child, spawn_error) = match cmd.spawn() {
        Ok(child) => (Some(child), None),
        Err(err) => (None, Some(err.to_string())),
    };
    let mut child = child;
    let pipes = child
        .as_mut()
        .map(|c| (c.stdin.take(), c.stdout.take(), c.stderr.take()));
    let (stdin, stdout, stderr) = pipes.unwrap_or((None, None, None));
    let inner = Arc::new(Inner {
        state: Mutex::new(State {
            alive: child.is_some(),
            resume_id: spec.resume.clone(),
            ..State::default()
        }),
        stdin: tokio::sync::Mutex::new(stdin),
        pid: child.as_ref().and_then(Child::id),
        spawn_error,
        init: OnceCell::new(),
        opening: tokio::sync::Mutex::new(()),
        vault: spec.vault_dir.clone(),
        system: spec.system.clone(),
        model: spec.model.clone(),
        options,
        runtime: Handle::current(),
    });
    if let Some(stderr) = stderr {
        tokio::spawn(keep_stderr(Arc::downgrade(&inner), stderr));
    }
    if let (Some(child), Some(stdout)) = (child, stdout) {
        tokio::spawn(read_loop(Arc::downgrade(&inner), child, stdout));
    }
    Arc::new(CodexSession { inner })
}

async fn keep_stderr(inner: Weak<Inner>, mut stderr: ChildStderr) {
    let mut buf = [0u8; 4096];
    while let Ok(n) = stderr.read(&mut buf).await {
        if n == 0 {
            return;
        }
        let Some(inner) = inner.upgrade() else {
            return;
        };
        let mut st = lock(&inner.state);
        st.stderr.push_str(&String::from_utf8_lossy(&buf[..n]));
        let len = st.stderr.chars().count();
        if len > STDERR_TAIL {
            st.stderr = st.stderr.chars().skip(len - STDERR_TAIL).collect();
        }
    }
}

/// 줄을 읽는다 — 프로세스가 끝나면 남은 줄을 잠깐 더 읽고 끝을 알린다. 손주(MCP 서버)가 stdout 을 물려받아 살아 있어도
/// 끝은 프로세스 종료로 안다(옛 판 `exit` 이벤트)
async fn read_loop(inner: Weak<Inner>, mut child: Child, stdout: ChildStdout) {
    let mut lines = BufReader::new(stdout).lines();
    let status = loop {
        tokio::select! {
            line = lines.next_line() => match line {
                Ok(Some(line)) => {
                    let Some(inner) = inner.upgrade() else {
                        return;
                    };
                    inner.on_line(&line);
                }
                _ => break child.wait().await,
            },
            status = child.wait() => {
                let drain = async {
                    while let Ok(Some(line)) = lines.next_line().await {
                        let Some(inner) = inner.upgrade() else {
                            return;
                        };
                        inner.on_line(&line);
                    }
                };
                let _ = tokio::time::timeout(EXIT_DRAIN, drain).await;
                break status;
            }
        }
    };
    let cause = match status {
        Ok(status) => match status.code() {
            Some(code) => format!("codex exited ({code})"),
            None => "codex exited (signal)".to_string(),
        },
        Err(err) => err.to_string(),
    };
    if let Some(inner) = inner.upgrade() {
        inner.ended(cause);
    }
}

impl Inner {
    async fn write(&self, message: Value) {
        let mut stdin = self.stdin.lock().await;
        let Some(pipe) = stdin.as_mut() else {
            return;
        };
        let line = format!("{message}\n");
        if pipe.write_all(line.as_bytes()).await.is_err() || pipe.flush().await.is_err() {
            // 프로세스가 끝났다 — 끝은 read_loop 가 알린다
            *stdin = None;
        }
    }

    async fn request(&self, method: &str, params: Value) -> Result<Value, String> {
        let (tx, rx) = oneshot::channel();
        let id = {
            let mut st = lock(&self.state);
            if !st.alive {
                let stderr = st.stderr.trim();
                return Err(if stderr.is_empty() {
                    "codex exited".to_string()
                } else {
                    stderr.to_string()
                });
            }
            st.next_rpc += 1;
            let id = st.next_rpc;
            st.waiting.insert(id, tx);
            id
        };
        self.write(json!({"id": id, "method": method, "params": params}))
            .await;
        rx.await.unwrap_or_else(|_| Err("codex exited".to_string()))
    }

    fn on_line(self: &Arc<Self>, line: &str) {
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let method = message.get("method").and_then(Value::as_str);
        let id = message.get("id").filter(|i| !i.is_null());
        match (method, id) {
            // 서버가 묻는 요청 — 승인 없이 도는 thread 라 승인 요청은 오지 않는다. 사용자 MCP 서버의 입력 요청은
            // 사양대로 거절하고, 나머지는 다루지 않는다고 답해 기다리지 않게 한다
            (Some(method), Some(id)) => {
                let reply = if method == "mcpServer/elicitation/request" {
                    json!({"id": id, "result": {"action": "decline", "content": null, "_meta": null}})
                } else {
                    json!({"id": id, "error": {"code": -32601, "message": "request not handled by the app"}})
                };
                let me = Arc::clone(self);
                self.runtime.spawn(async move { me.write(reply).await });
            }
            (Some(method), None) => {
                let empty = json!({});
                let params = message.get("params").unwrap_or(&empty);
                self.on_notification(method, params);
            }
            (None, Some(id)) => {
                let Some(id) = id.as_u64() else {
                    return;
                };
                let waiter = lock(&self.state).waiting.remove(&id);
                if let Some(waiter) = waiter {
                    let _ = waiter.send(rpc_reply(&message));
                }
            }
            (None, None) => {}
        }
    }

    /// 알림 하나를 도는 턴의 이벤트로 옮긴다
    fn on_notification(self: &Arc<Self>, method: &str, params: &Value) {
        let mut st = lock(&self.state);
        let Some(turn) = st.current.as_ref() else {
            return;
        };
        let turn_id = turn.id;
        // 보내기 전 알림(MCP 시작 상태 등)은 시작 타이머를 늦추지 않는다
        if turn.sent {
            self.arm_timer(&mut st, turn_id);
        }
        let item_type = text_of(params, "/item/type");
        let send = |st: &mut State, event: EngineEvent| {
            if let Some(turn) = st.current.as_ref() {
                let _ = turn.tx.send(event);
            }
        };
        match method {
            "turn/started" => {
                let id = text_of(params, "/turn/id");
                let unknown = st.current.as_ref().is_some_and(|t| t.rpc_id.is_none());
                if !id.is_empty() && unknown {
                    self.know_turn(&mut st, turn_id, id.to_string());
                }
            }
            "item/agentMessage/delta" => {
                let delta = text_of(params, "/delta");
                if !delta.is_empty() {
                    // 한 턴의 답이 여러 메시지 item 으로 오면 앞 메시지 끝과 다음 메시지 첫 글이 붙는다("…겠습니다.Rust 는")
                    let item = text_of(params, "/itemId").to_string();
                    let next_message = st
                        .current
                        .as_mut()
                        .and_then(|t| t.text_item.replace(item.clone()))
                        .is_some_and(|prev| prev != item);
                    if next_message {
                        send(
                            &mut st,
                            EngineEvent::Text {
                                text: "\n\n".into(),
                            },
                        );
                    }
                    send(&mut st, EngineEvent::Text { text: delta.into() });
                }
            }
            "item/reasoning/summaryTextDelta" => {
                let delta = text_of(params, "/delta");
                if !delta.is_empty() {
                    send(&mut st, EngineEvent::Thinking { text: delta.into() });
                }
            }
            "item/completed" => {
                if item_type == "contextCompaction" {
                    self.on_compacted(&mut st);
                }
            }
            "item/started" => match item_type {
                "contextCompaction" => self.on_compacted(&mut st),
                "commandExecution" => send(
                    &mut st,
                    EngineEvent::Tool {
                        name: "command".into(),
                        target: text_of(params, "/item/command").into(),
                    },
                ),
                "mcpToolCall" => send(
                    &mut st,
                    EngineEvent::Tool {
                        name: text_of(params, "/item/tool").into(),
                        target: String::new(),
                    },
                ),
                "fileChange" => {
                    let changes = params
                        .pointer("/item/changes")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    for change in changes {
                        if let Some(path) = change.get("path").and_then(Value::as_str) {
                            send(&mut st, EngineEvent::FileChange { path: path.into() });
                        }
                    }
                }
                _ => {}
            },
            "thread/compacted" => self.on_compacted(&mut st),
            "error" => {
                // 다시 시도하는 오류는 지나간다 — 끝내 실패하면 turn/completed 가 failed 로 온다
                if params.get("willRetry").and_then(Value::as_bool) == Some(true) {
                    return;
                }
                let raw = text_of(params, "/error/message");
                if raw.is_empty() {
                    return;
                }
                if let Some(turn) = st.current.as_mut() {
                    turn.errored = true;
                    let _ = turn.tx.send(EngineEvent::Fail {
                        reason: FailReason::Engine,
                        detail: error_text(Some(raw)),
                    });
                }
            }
            "turn/completed" => {
                let status = text_of(params, "/turn/status");
                let Some(turn) = st.current.as_ref() else {
                    return;
                };
                if turn.canceled || status == "interrupted" {
                    let canceled = !turn.timed_out;
                    self.end_turn(&mut st, false, canceled);
                } else if status == "failed" {
                    // error 알림이 이미 같은 사유를 냈으면 한 번만 보인다
                    if !turn.errored {
                        let _ = turn.tx.send(EngineEvent::Fail {
                            reason: FailReason::Engine,
                            detail: error_text(Some(text_of(params, "/turn/error/message"))),
                        });
                    }
                    self.end_turn(&mut st, false, false);
                } else {
                    self.end_turn(&mut st, true, false);
                }
            }
            _ => {}
        }
    }

    /// 압축 알림 — 턴 알림 없이 압축만 오면 그것으로 `/compact` 턴을 끝낸다
    fn on_compacted(&self, st: &mut State) {
        let Some(turn) = st.current.as_mut() else {
            return;
        };
        if !turn.compacted {
            turn.compacted = true;
            let _ = turn.tx.send(EngineEvent::Compacted);
        }
        if turn.compact && turn.rpc_id.is_none() {
            self.end_turn(st, true, false);
        }
    }

    /// turn id 를 알았다 — 그 전에 멈춤을 눌렀으면 지금 보낸다
    fn know_turn(self: &Arc<Self>, st: &mut State, turn_id: u64, rpc_id: String) {
        let Some(turn) = st.current.as_mut().filter(|t| t.id == turn_id) else {
            return;
        };
        turn.rpc_id = Some(rpc_id);
        if turn.canceled {
            self.interrupt_turn(st, turn_id);
        }
    }

    /// 턴을 닫는다 — done 하나를 보낸 뒤 채널을 닫는다(바쁨 표시가 먼저 풀린다)
    fn end_turn(&self, st: &mut State, ok: bool, canceled: bool) {
        let Some(mut turn) = st.current.take() else {
            return;
        };
        if let Some(timer) = turn.timer.take() {
            timer.abort();
        }
        if let Some(dir) = turn.image_dir.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
        let _ = turn.tx.send(EngineEvent::Done { ok, canceled });
    }

    fn fail(&self, st: &mut State, event: EngineEvent) {
        if let Some(turn) = st.current.as_ref() {
            let _ = turn.tx.send(event);
        }
        self.end_turn(st, false, false);
    }

    /// 알림이 끊긴 채 시간이 지나면 멈춘다
    fn arm_timer(self: &Arc<Self>, st: &mut State, turn_id: u64) {
        let Some(turn) = st.current.as_mut().filter(|t| t.id == turn_id) else {
            return;
        };
        if let Some(timer) = turn.timer.take() {
            timer.abort();
        }
        turn.timer_seq += 1;
        let seq = turn.timer_seq;
        let me = Arc::downgrade(self);
        let wait = self.options.turn_timeout;
        turn.timer = Some(self.runtime.spawn(async move {
            tokio::time::sleep(wait).await;
            if let Some(me) = me.upgrade() {
                me.on_timeout(turn_id, seq);
            }
        }));
    }

    fn on_timeout(self: &Arc<Self>, turn_id: u64, seq: u64) {
        let mut st = lock(&self.state);
        let Some(turn) = st
            .current
            .as_mut()
            .filter(|t| t.id == turn_id && t.timer_seq == seq)
        else {
            return;
        };
        turn.timed_out = true;
        turn.timer = None;
        let _ = turn.tx.send(EngineEvent::Fail {
            reason: FailReason::TimedOut,
            detail: String::new(),
        });
        self.interrupt_turn(&mut st, turn_id);
    }

    /// 멈춤 요청 — 시간 안에 턴이 끝나지 않으면 프로세스째 끈다(남은 출력이 다음 턴에 섞이지 않게)
    fn interrupt_turn(self: &Arc<Self>, st: &mut State, turn_id: u64) {
        let Some(turn) = st.current.as_mut().filter(|t| t.id == turn_id) else {
            return;
        };
        if turn.interrupt_sent {
            return;
        }
        turn.interrupt_sent = true;
        let guard = Arc::downgrade(self);
        let grace = self.options.interrupt_grace;
        self.runtime.spawn(async move {
            tokio::time::sleep(grace).await;
            if let Some(me) = guard.upgrade() {
                me.shut(turn_id);
            }
        });
        let (Some(thread), Some(rpc)) = (st.thread_id.clone(), turn.rpc_id.clone()) else {
            return;
        };
        let me = Arc::clone(self);
        self.runtime.spawn(async move {
            let params = json!({"threadId": thread, "turnId": rpc});
            if let Err(err) = me.request("turn/interrupt", params).await {
                eprintln!("[doki] codex interrupt request failed: {err}");
            }
        });
    }

    fn shut(&self, turn_id: u64) {
        {
            let mut st = lock(&self.state);
            let Some(turn) = st.current.as_ref().filter(|t| t.id == turn_id) else {
                return;
            };
            // 시간 초과로 끄는 것은 사람이 누른 멈춤이 아니다
            if turn.timed_out {
                self.end_turn(&mut st, false, false);
            }
        }
        self.close();
    }

    fn close(&self) {
        {
            let mut st = lock(&self.state);
            if st.closed {
                return;
            }
            st.closed = true;
            self.end_turn(&mut st, false, true);
        }
        // 옛 판처럼 입력을 닫고 바로 그룹째 끈다(MCP 손주까지) — 남은 줄·끝은 read_loop 가 거둔다.
        // 프로세스가 이미 스스로 끝났어도 그룹에 남은 손주를 끈다
        kill_tree(self.pid);
        if let Ok(mut stdin) = self.stdin.try_lock() {
            *stdin = None;
        }
    }

    /// 프로세스가 끝났다 — 기다리던 요청은 실패로, 도는 턴은 연 뒤면 세션 끝·열기 전이면 업데이트 권유로
    fn ended(&self, cause: String) {
        let mut st = lock(&self.state);
        if !st.alive {
            return;
        }
        st.alive = false;
        for (_, waiter) in st.waiting.drain() {
            let _ = waiter.send(Err(cause.clone()));
        }
        if st.closed {
            return;
        }
        let stderr = st.stderr.trim();
        let detail = if stderr.is_empty() {
            cause
        } else {
            stderr.to_string()
        };
        let reason = if st.initialized {
            FailReason::SessionDied
        } else {
            FailReason::CodexUpdateRequired
        };
        self.fail(&mut st, EngineEvent::Fail { reason, detail });
    }

    async fn initialize(&self) -> Result<(), String> {
        self.init
            .get_or_init(|| async {
                let params = json!({
                    "clientInfo": {"name": "doki", "title": null, "version": "1"},
                    "capabilities": null
                });
                self.request("initialize", params).await?;
                lock(&self.state).initialized = true;
                self.write(json!({"method": "initialized"})).await;
                Ok(())
            })
            .await
            .clone()
    }

    /// thread 를 처음 한 번 연다 — resume 이면 앞 대화를 붙인다. 실패한 열기는 기억하지 않고, 앞 thread 가 사라졌을
    /// 때만 버린다 — 그 밖의 실패는 다음 턴이 같은 thread 를 다시 붙인다
    async fn open_thread(&self, readonly: bool) -> Result<String, String> {
        let _opening = self.opening.lock().await;
        let resume = {
            let st = lock(&self.state);
            if let Some(id) = &st.thread_id {
                return Ok(id.clone());
            }
            st.resume_id.clone()
        };
        let mut params = json!({
            "cwd": self.vault,
            "approvalPolicy": "never",
            "sandbox": thread_sandbox(readonly),
            "developerInstructions": self.system,
        });
        if let Some(model) = &self.model {
            params["model"] = json!(model);
        }
        let result = match &resume {
            Some(id) => {
                params["threadId"] = json!(id);
                self.request("thread/resume", params).await
            }
            None => self.request("thread/start", params).await,
        };
        match result {
            Err(raw) => {
                if session_expired(&raw) {
                    lock(&self.state).resume_id = None;
                }
                Err(raw)
            }
            Ok(value) => {
                let id = text_of(&value, "/thread/id");
                if id.is_empty() {
                    return Err(NO_THREAD_ID.to_string());
                }
                lock(&self.state).thread_id = Some(id.to_string());
                Ok(id.to_string())
            }
        }
    }

    /// 그림은 임시 폴더의 파일로 보낸다 — 턴이 끝나면 폴더째 지운다
    fn images_for(&self, turn_id: u64, images: &[ChatImage]) -> Result<Vec<Value>, String> {
        if images.is_empty() {
            return Ok(Vec::new());
        }
        let dir = std::env::temp_dir().join(format!("doki-image-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        let mut written = || -> Result<(), String> {
            for (i, image) in images.iter().enumerate() {
                let path = dir.join(format!("{}.{}", i + 1, ext_of(&image.media_type)));
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(&image.data)
                    .map_err(|e| e.to_string())?;
                std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
                out.push(json!({"type": "localImage", "path": path}));
            }
            Ok(())
        };
        let result = written();
        let mut st = lock(&self.state);
        match st.current.as_mut().filter(|t| t.id == turn_id) {
            // 그림을 쓰는 사이 턴이 끝났다 — 남은 그림을 지운다
            None => {
                let _ = std::fs::remove_dir_all(&dir);
                Ok(Vec::new())
            }
            Some(turn) => {
                turn.image_dir = Some(dir);
                result.map(|()| out)
            }
        }
    }

    fn is_current(&self, turn_id: u64) -> bool {
        lock(&self.state)
            .current
            .as_ref()
            .is_some_and(|t| t.id == turn_id)
    }

    async fn start(self: Arc<Self>, turn_id: u64, turn: SessionTurn, compact: bool) {
        if let Err(raw) = self.run_start(turn_id, &turn, compact).await {
            let mut st = lock(&self.state);
            if !st.current.as_ref().is_some_and(|t| t.id == turn_id) {
                return;
            }
            let reason = if st.initialized {
                FailReason::Engine
            } else {
                FailReason::CodexUpdateRequired
            };
            self.fail(
                &mut st,
                EngineEvent::Fail {
                    reason,
                    detail: raw,
                },
            );
        }
    }

    async fn run_start(
        self: &Arc<Self>,
        turn_id: u64,
        turn: &SessionTurn,
        compact: bool,
    ) -> Result<(), String> {
        self.initialize().await?;
        let thread = self.open_thread(turn.readonly).await?;
        {
            let mut st = lock(&self.state);
            let Some(current) = st.current.as_mut().filter(|t| t.id == turn_id) else {
                return Ok(());
            };
            let _ = current.tx.send(EngineEvent::Session { id: thread.clone() });
            current.sent = true;
            self.arm_timer(&mut st, turn_id);
        }
        if compact {
            // 압축은 질문이 아니라 thread 에 거는 요청이다 — 끝은 turn/completed(또는 압축 알림)로 온다
            self.request("thread/compact/start", json!({"threadId": thread}))
                .await?;
            return Ok(());
        }
        let images = self.images_for(turn_id, &turn.images)?;
        if !self.is_current(turn_id) {
            return Ok(());
        }
        let mut input = vec![json!({"type": "text", "text": turn.prompt, "text_elements": []})];
        input.extend(images);
        let mut params = json!({
            "threadId": thread,
            "input": input,
            "sandboxPolicy": sandbox_policy(turn.readonly, &self.vault),
        });
        if let Some(model) = &turn.model {
            params["model"] = json!(model);
        }
        let started = self.request("turn/start", params).await?;
        let id = text_of(&started, "/turn/id");
        if !id.is_empty() {
            let mut st = lock(&self.state);
            let unknown = st
                .current
                .as_ref()
                .is_some_and(|t| t.id == turn_id && t.rpc_id.is_none());
            if unknown {
                self.know_turn(&mut st, turn_id, id.to_string());
            }
        }
        Ok(())
    }

    /// 시작이 멈춰 있으면(initialize·thread 열기 무응답) 기다리지 않고 끈다 — 풀이 다음 질문에 다시 연다
    fn on_start_stalled(&self, turn_id: u64) {
        {
            let mut st = lock(&self.state);
            let Some(turn) = st.current.as_ref().filter(|t| t.id == turn_id) else {
                return;
            };
            if turn.sent {
                return;
            }
            let event = if st.initialized {
                EngineEvent::Fail {
                    reason: FailReason::TimedOut,
                    detail: String::new(),
                }
            } else {
                EngineEvent::Fail {
                    reason: FailReason::CodexUpdateRequired,
                    detail: START_STALLED.to_string(),
                }
            };
            self.fail(&mut st, event);
        }
        self.close();
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        let st = lock(&self.state);
        // 이미 거둔 프로세스의 pid 는 다른 프로그램에 다시 쓰였을 수 있다
        if !st.closed && st.alive {
            kill_tree(self.pid);
        }
    }
}

impl ChatSession for CodexSession {
    fn alive(&self) -> bool {
        let st = lock(&self.inner.state);
        st.alive && !st.closed
    }

    fn busy(&self) -> bool {
        lock(&self.inner.state).current.is_some()
    }

    fn turn(&self, turn: SessionTurn) -> UnboundedReceiver<EngineEvent> {
        let (tx, rx) = mpsc::unbounded_channel();
        let refuse = |reason: FailReason, detail: String| {
            let _ = tx.send(EngineEvent::Fail { reason, detail });
            let _ = tx.send(EngineEvent::Done {
                ok: false,
                canceled: false,
            });
        };
        let mut st = lock(&self.inner.state);
        if st.current.is_some() {
            refuse(FailReason::SessionBusy, String::new());
            return rx;
        }
        if let Some(err) = &self.inner.spawn_error {
            refuse(FailReason::CodexUpdateRequired, err.clone());
            return rx;
        }
        if !st.alive || st.closed {
            refuse(FailReason::SessionDied, st.stderr.trim().to_string());
            return rx;
        }
        st.next_turn += 1;
        let turn_id = st.next_turn;
        let compact = turn.prompt.trim() == "/compact";
        let me = Arc::downgrade(&self.inner);
        let wait = self.inner.options.start_timeout;
        let timer = self.inner.runtime.spawn(async move {
            tokio::time::sleep(wait).await;
            if let Some(me) = me.upgrade() {
                me.on_start_stalled(turn_id);
            }
        });
        st.current = Some(Turn {
            id: turn_id,
            tx: tx.clone(),
            rpc_id: None,
            canceled: false,
            timed_out: false,
            errored: false,
            timer: Some(timer),
            timer_seq: 0,
            sent: false,
            interrupt_sent: false,
            text_item: None,
            compact,
            compacted: false,
            image_dir: None,
        });
        drop(st);
        drop(tx);
        self.inner
            .runtime
            .spawn(Arc::clone(&self.inner).start(turn_id, turn, compact));
        rx
    }

    fn interrupt(&self) {
        let mut st = lock(&self.inner.state);
        let Some(turn) = st.current.as_mut() else {
            return;
        };
        if turn.canceled {
            return;
        }
        turn.canceled = true;
        // 아직 보낸 질문이 없다(시작·thread 여는 중) — 멈출 것 없이 끝낸다
        if !turn.sent {
            return self.inner.end_turn(&mut st, false, true);
        }
        // 보냈지만 turn id 를 아직 모른다 — 알게 되면 know_turn 이 멈춤을 보낸다
        if turn.rpc_id.is_some() {
            let turn_id = turn.id;
            self.inner.interrupt_turn(&mut st, turn_id);
        }
    }

    fn respond(&self, _id: &str, _allow: bool) {
        // 승인 없이 도는 thread — 기다리는 요청이 없다
    }

    fn commands(&self) -> BoxFuture<'static, Vec<ChatSkill>> {
        Box::pin(async { Vec::new() })
    }

    fn close(&self) {
        self.inner.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_reply_is_a_failure_even_with_a_result() {
        assert_eq!(
            rpc_reply(&json!({"id": 1, "result": {"a": 1}})),
            Ok(json!({"a": 1}))
        );
        assert_eq!(rpc_reply(&json!({"id": 1})), Ok(Value::Null));
        assert_eq!(
            rpc_reply(&json!({"id": 1, "result": null, "error": null})),
            Ok(Value::Null)
        );
        assert_eq!(
            rpc_reply(&json!({"id": 1, "error": {"code": -32600, "message": "no rollout found"}})),
            Err("no rollout found".to_string())
        );
        assert_eq!(
            rpc_reply(&json!({"id": 1, "result": {}, "error": {"code": 1}})),
            Err("codex request failed".to_string())
        );
    }

    #[test]
    fn readonly_turns_read_only_and_writing_turns_write_inside_the_vault_only() {
        let vault = Path::new("/v");
        assert_eq!(
            sandbox_policy(true, vault),
            json!({"type": "readOnly", "networkAccess": false})
        );
        let write = sandbox_policy(false, vault);
        assert_eq!(write["type"], "workspaceWrite");
        assert_eq!(write["writableRoots"], json!(["/v"]));
        assert_eq!(write["networkAccess"], false);
        assert_eq!(thread_sandbox(true), "read-only");
        assert_eq!(thread_sandbox(false), "workspace-write");
    }
}
