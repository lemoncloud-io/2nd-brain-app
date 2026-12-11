//! pi 채팅 세션 — `pi --mode rpc` 하나를 대화 내내 켜 두고 `prompt` 명령으로 턴을 보낸다.
//! 줄: 명령 `{id, type}` · 답 `{type: "response", id, command, success}` · 이벤트는 `pi --mode json` 과 같다([`PiParser`]).
//! 턴의 끝은 `agent_settled`(다시 시도·압축이 `agent_end` 뒤에 올 수 있다). 승인은 앱이 쓴 확장이 읽기 도구 밖의 호출마다
//! `extension_ui_request`(confirm, 제목 [`PI_PERMISSION_TITLE`])로 묻는다 — 모드·읽기 전용 턴은 앱이 바로 답하고 나머지는 승인 카드.
//! 확장을 못 쓰면 승인을 물을 길이 없어 읽기 도구만 준다. 실측: pi 1.6.1(2026-12-08).
//!
//! ui-hangul-ignore: 개발자 주석

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use doki_engine::local::take_local_models;
use doki_engine::pi::{
    PI_EXTENSION_ENV, PI_ISOLATION_ARGS, PI_PERMISSION_TITLE, PI_READ_TOOLS, PiParser,
    pi_extension_config, pi_mcp_tool_pattern, pi_tool_name,
};
use doki_engine::process::kill_tree;
use doki_engine::stream::oneshot_target;
use doki_engine::{EngineEvent, FailReason};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::runtime::Handle;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::sync::oneshot;

use crate::claude::PromptFile;
use crate::session::{
    BoxFuture, ChatPermissionMode, ChatSession, ChatSkill, SessionSpec, SessionTurn,
};

const STDERR_TAIL: usize = 2000;
/// 프로세스가 끝난 뒤 남은 줄을 더 읽는 시간
const EXIT_DRAIN: Duration = Duration::from_millis(200);
/// 승인을 물어도 되는 도구 — 이 밖은 묻지 않고 막는다
const WRITE_TOOLS: [&str; 3] = ["write", "edit", "bash"];
/// 파일 고치기 — `edits` 모드는 묻지 않는다
const EDIT_TOOLS: [&str; 2] = ["write", "edit"];

#[derive(Debug, Clone, Default)]
pub struct PiSessionOptions {
    /// 앱 데이터 폴더에 쓴 확장(`write_pi_extension`) — None 이면 읽기 도구만
    pub extension: Option<PathBuf>,
}

/// `pi --mode rpc` 인자 — 쓰기 도구는 확장의 승인 묻기가 있을 때만 준다.
/// `prompt_file` 이 있으면 시스템 프롬프트 글 대신 그 파일 경로를 `--append-system-prompt` 에 싣는다
/// (pi 문서: 이 옵션은 글 또는 있는 파일을 받는다 — https://docs.pi.dev/latest/cli).
/// 파일을 받지 못하는 옛 pi 는 경로를 프롬프트 글로 읽어 오류 없이 엉뚱한 시스템 프롬프트로 돈다
pub fn pi_session_args(
    spec: &SessionSpec,
    extension: Option<&Path>,
    prompt_file: Option<&Path>,
) -> Vec<String> {
    let mut args: Vec<String> = ["--mode", "rpc"]
        .iter()
        .chain(&PI_ISOLATION_ARGS)
        .map(|a| (*a).to_string())
        .collect();
    let mut tools: Vec<String> = PI_READ_TOOLS.iter().map(|t| (*t).to_string()).collect();
    let servers: Vec<_> = spec.mcp.iter().filter(|s| s.enabled).collect();
    match extension {
        Some(path) => {
            tools.extend(WRITE_TOOLS.iter().map(|t| (*t).to_string()));
            tools.extend(servers.iter().map(|s| pi_mcp_tool_pattern(&s.name)));
            args.extend(["-e".to_string(), path.to_string_lossy().into_owned()]);
            if servers.is_empty() {
                args.push("--no-mcp".into());
            }
        }
        None => args.push("--no-mcp".into()),
    }
    args.extend(["--tools".to_string(), tools.join(",")]);
    if !spec.system.trim().is_empty() {
        let value =
            prompt_file.map_or_else(|| spec.system.clone(), |f| f.to_string_lossy().into_owned());
        args.extend(["--append-system-prompt".to_string(), value]);
    }
    if let Some(model) = &spec.model {
        args.extend(["--model".to_string(), model.clone()]);
    }
    args
}

/// 승인 요청에 앱이 바로 답할 수 있으면 그 답 — None 이면 사람에게 묻는다
/// `in_vault` — 고치려는 파일이 보관함 안이다. 보관함 밖 쓰기는 `edits` 에서도 카드로 묻는다(자료에 심긴 지시가 홈 설정을 고치지 않게).
/// 읽기 전용 턴은 MCP 도 막는다(Claude 의 읽기 턴보다 좁다 — 위키화 중에는 보관함을 바꿀 수 있는 것을 하나도 주지 않는다)
pub fn auto_answer(
    tool: &str,
    mode: ChatPermissionMode,
    readonly: bool,
    in_vault: bool,
) -> Option<bool> {
    if readonly || (!WRITE_TOOLS.contains(&tool) && !tool.starts_with("mcp__")) {
        return Some(false);
    }
    match mode {
        ChatPermissionMode::All => Some(true),
        ChatPermissionMode::Edits if in_vault && EDIT_TOOLS.contains(&tool) => Some(true),
        _ => None,
    }
}

/// 경로가 보관함 안인가 — 상대 경로는 보관함 기준, `..` 는 글자로 접고, 있는 조상은 실제 경로로 본다(링크로 빠져나가지 않게)
pub fn inside_vault(vault: &Path, path: &str) -> bool {
    // pi 는 `~`·`@`·`file://` 꼴을 제가 풀어 쓴다(홈·절대 경로) — 따라 풀지 않고 묻는 쪽으로 닫는다
    if path.is_empty()
        || path.starts_with('~')
        || path.starts_with('@')
        || path.starts_with("file:")
        || path.contains("://")
    {
        return false;
    }
    let mut lexical = PathBuf::new();
    for part in vault.join(path).components() {
        match part {
            Component::ParentDir => {
                if !lexical.pop() {
                    return false;
                }
            }
            Component::CurDir => {}
            other => lexical.push(other),
        }
    }
    let mut existing = lexical.as_path();
    let mut rest = Vec::new();
    while !existing.exists() {
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_owned());
                existing = parent;
            }
            _ => return false,
        }
    }
    let (Ok(mut real), Ok(vault)) = (
        std::fs::canonicalize(existing),
        std::fs::canonicalize(vault),
    ) else {
        return false;
    };
    real.extend(rest.iter().rev());
    // 보관함의 `.git` 은 보관함 안이어도 묻는다 — `.git/config` 의 sshCommand·credential.helper·include 가 내 권한으로 돈다
    // (Codex 도 `.git` 은 읽기 전용이다)
    match real.strip_prefix(&vault) {
        Ok(inner) => inner.components().next() != Some(Component::Normal(".git".as_ref())),
        Err(_) => false,
    }
}

struct Turn {
    id: u64,
    tx: UnboundedSender<EngineEvent>,
    mode: ChatPermissionMode,
    readonly: bool,
    /// prompt 를 보냈다 — 그 전에 멈추면 보낼 것 없이 끝낸다
    sent: bool,
    canceled: bool,
    /// agent_end 에서 읽은 결과(마지막 답이 실패했나)
    error: Option<String>,
}

type Waiting = HashMap<String, oneshot::Sender<Result<Value, String>>>;

#[derive(Default)]
struct State {
    current: Option<Turn>,
    next_turn: u64,
    next_rpc: u64,
    alive: bool,
    closed: bool,
    waiting: Waiting,
    /// 승인 카드로 보낸 요청 — 답(respond)이나 멈춤을 기다린다
    asking: HashSet<String>,
    parser: PiParser,
    /// 지금 열린 모델 — 턴의 모델이 다르면 set_model
    model: Option<String>,
    /// 우리가 맞춘 생각 깊이 — None 이면 pi 가 연 그대로. 턴의 effort 가 다르면 set_thinking_level
    effort: Option<String>,
    /// pi 가 처음 연 생각 깊이 — 기본으로 되돌릴 때 쓴다. 처음 바꾸기 전에 get_state 로 물어 둔다
    opened_effort: Option<String>,
    stderr: String,
}

struct Inner {
    state: Mutex<State>,
    stdin: tokio::sync::Mutex<Option<ChildStdin>>,
    pid: Option<u32>,
    spawn_error: Option<String>,
    vault: PathBuf,
    runtime: Handle,
    /// 세션이 버려질 때 지운다
    _prompt_file: Option<PromptFile>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct PiSession {
    inner: Arc<Inner>,
}

/// 세션을 연다 — 프로세스를 바로 띄운다. tokio 런타임 안에서 불러야 한다
pub fn open_pi_session(spec: SessionSpec, options: PiSessionOptions) -> Arc<dyn ChatSession> {
    let extension = options.extension.as_deref();
    let mut env = spec.env.clone();
    let local = take_local_models(&mut env);
    env.retain(|(k, _)| k != PI_EXTENSION_ENV);
    if extension.is_some()
        && let Some(config) = pi_extension_config(&spec.mcp, true, local.as_ref())
    {
        env.push((PI_EXTENSION_ENV.into(), config));
    }
    // Windows `.cmd` 에는 줄바꿈이 든 인자를 못 넘긴다 — 그때만 시스템 프롬프트를 파일로.
    // pi_session_args 가 프롬프트를 싣는 조건(공백뿐이면 싣지 않는다) 밖에서는 파일을 만들지 않는다
    let prompt_file = (!spec.system.trim().is_empty())
        .then(|| PromptFile::for_spec(&spec, cfg!(windows)))
        .flatten();
    let mut cmd = Command::new(&spec.cli);
    cmd.args(pi_session_args(
        &spec,
        extension,
        prompt_file.as_ref().map(PromptFile::path),
    ))
    .current_dir(&spec.vault_dir)
    .env_clear()
    .envs(env.iter().map(|(k, v)| (k, v)))
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true);
    // 제 프로세스 그룹의 우두머리로 — 끌 때 MCP 서버 손주까지 그룹째
    #[cfg(unix)]
    cmd.process_group(0);
    #[cfg(windows)]
    cmd.creation_flags(doki_engine::process::CREATE_NO_WINDOW);
    let (mut child, spawn_error) = match cmd.spawn() {
        Ok(child) => (Some(child), None),
        Err(err) => (None, Some(err.to_string())),
    };
    let pipes = child
        .as_mut()
        .map(|c| (c.stdin.take(), c.stdout.take(), c.stderr.take()));
    let (stdin, stdout, stderr) = pipes.unwrap_or((None, None, None));
    let inner = Arc::new(Inner {
        state: Mutex::new(State {
            alive: child.is_some(),
            model: spec.model.clone(),
            ..State::default()
        }),
        stdin: tokio::sync::Mutex::new(stdin),
        pid: child.as_ref().and_then(Child::id),
        spawn_error,
        vault: spec.vault_dir.clone(),
        runtime: Handle::current(),
        _prompt_file: prompt_file,
    });
    if let Some(stderr) = stderr {
        tokio::spawn(keep_stderr(Arc::downgrade(&inner), stderr));
    }
    if let (Some(child), Some(stdout)) = (child, stdout) {
        tokio::spawn(read_loop(Arc::downgrade(&inner), child, stdout));
    }
    Arc::new(PiSession { inner })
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

/// 줄을 읽는다 — 줄은 LF 로만 나눈다(pi docs/rpc.md: JSON 문자열 안의 U+2028 은 줄 끝이 아니다)
async fn read_loop(inner: Weak<Inner>, mut child: Child, stdout: ChildStdout) {
    let mut reader = BufReader::new(stdout);
    let mut buf = Vec::new();
    let status = loop {
        buf.clear();
        tokio::select! {
            read = reader.read_until(b'\n', &mut buf) => match read {
                Ok(n) if n > 0 => {
                    let Some(inner) = inner.upgrade() else {
                        return;
                    };
                    inner.on_line(String::from_utf8_lossy(&buf).trim_end_matches(['\n', '\r']));
                }
                _ => break child.wait().await,
            },
            status = child.wait() => {
                let drain = async {
                    loop {
                        buf.clear();
                        match reader.read_until(b'\n', &mut buf).await {
                            Ok(n) if n > 0 => {}
                            _ => return,
                        }
                        let Some(inner) = inner.upgrade() else {
                            return;
                        };
                        inner.on_line(String::from_utf8_lossy(&buf).trim_end_matches(['\n', '\r']));
                    }
                };
                let _ = tokio::time::timeout(EXIT_DRAIN, drain).await;
                break status;
            }
        }
    };
    let cause = match status {
        Ok(status) => match status.code() {
            Some(code) => format!("pi exited ({code})"),
            None => "pi exited (signal)".to_string(),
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

    /// 명령 하나 — 같은 id 의 response 를 기다린다. 실패(success: false)는 Err
    async fn request(&self, mut command: Value) -> Result<Value, String> {
        let (tx, rx) = oneshot::channel();
        let id = {
            let mut st = lock(&self.state);
            if !st.alive {
                return Err("pi exited".to_string());
            }
            st.next_rpc += 1;
            let id = format!("doki-{}", st.next_rpc);
            st.waiting.insert(id.clone(), tx);
            id
        };
        command["id"] = json!(id);
        self.write(command).await;
        rx.await.unwrap_or_else(|_| Err("pi exited".to_string()))
    }

    fn on_line(self: &Arc<Self>, line: &str) {
        let Ok(message @ Value::Object(_)) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let kind = message.get("type").and_then(Value::as_str);
        match kind {
            Some("response") => self.on_response(&message),
            Some("extension_ui_request") => self.on_ui_request(&message),
            Some("agent_settled") => {
                let mut st = lock(&self.state);
                self.settle(&mut st);
            }
            _ => {
                let mut st = lock(&self.state);
                let parsed = st.parser.parse_message(&message);
                let Some(turn) = st.current.as_mut() else {
                    return;
                };
                for event in parsed.events {
                    let _ = turn.tx.send(event);
                }
                if let Some(result) = parsed.result {
                    turn.error = (!result.ok).then_some(result.message);
                }
            }
        }
    }

    fn on_response(&self, message: &Value) {
        let Some(id) = message.get("id").and_then(Value::as_str) else {
            return;
        };
        let Some(waiter) = lock(&self.state).waiting.remove(id) else {
            return;
        };
        let reply = if message.get("success") == Some(&Value::Bool(true)) {
            Ok(message.get("data").cloned().unwrap_or(Value::Null))
        } else {
            Err(message
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("pi refused the command")
                .to_string())
        };
        let _ = waiter.send(reply);
    }

    /// 확장이 묻는다 — 우리 승인 요청이면 모드대로 답하거나 승인 카드로, 다른 확장의 대화 상자는 닫는다(턴이 멈추지 않게)
    fn on_ui_request(self: &Arc<Self>, message: &Value) {
        let Some(id) = message.get("id").and_then(Value::as_str) else {
            return;
        };
        let method = message.get("method").and_then(Value::as_str);
        if !matches!(method, Some("confirm" | "select" | "input" | "editor")) {
            return;
        }
        let title = message.get("title").and_then(Value::as_str);
        if method != Some("confirm") || title != Some(PI_PERMISSION_TITLE) {
            let line = json!({"type": "extension_ui_response", "id": id, "cancelled": true});
            let me = Arc::clone(self);
            self.runtime.spawn(async move { me.write(line).await });
            return;
        }
        let asked: Value = message
            .get("message")
            .and_then(Value::as_str)
            .and_then(|m| serde_json::from_str(m).ok())
            .unwrap_or(Value::Null);
        let tool = asked
            .get("tool")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let mut st = lock(&self.state);
        let decided = match st.current.as_ref() {
            Some(turn) if !turn.canceled => {
                let path = asked
                    .get("input")
                    .and_then(|i| i.get("path"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                auto_answer(
                    tool,
                    turn.mode,
                    turn.readonly,
                    inside_vault(&self.vault, path),
                )
            }
            _ => Some(false),
        };
        if let Some(allow) = decided {
            drop(st);
            return self.reply(id, allow);
        }
        st.asking.insert(id.to_string());
        if let Some(turn) = st.current.as_ref() {
            let _ = turn.tx.send(EngineEvent::Permission {
                id: id.to_string(),
                tool: pi_tool_name(tool).to_string(),
                target: oneshot_target(asked.get("input")),
                rule: None,
            });
        }
    }

    fn reply(self: &Arc<Self>, id: &str, allow: bool) {
        let line = json!({"type": "extension_ui_response", "id": id, "confirmed": allow});
        let me = Arc::clone(self);
        self.runtime.spawn(async move { me.write(line).await });
    }

    /// 턴이 끝났다(agent_settled) — 멈춤·실패·성공 중 하나로 닫는다
    fn settle(&self, st: &mut State) {
        let Some(turn) = st.current.as_ref() else {
            return;
        };
        if !turn.sent {
            return;
        }
        let (canceled, error) = (turn.canceled, turn.error.clone());
        match (canceled, error) {
            (true, _) => self.end_turn(st, false, true),
            (false, Some(detail)) => self.fail(
                st,
                EngineEvent::Fail {
                    reason: FailReason::Engine,
                    detail,
                },
            ),
            (false, None) => self.end_turn(st, true, false),
        }
    }

    /// 턴을 닫는다 — done 하나를 보낸 뒤 채널을 닫는다
    fn end_turn(&self, st: &mut State, ok: bool, canceled: bool) {
        st.asking.clear();
        if let Some(turn) = st.current.take() {
            let _ = turn.tx.send(EngineEvent::Done { ok, canceled });
        }
    }

    fn fail(&self, st: &mut State, event: EngineEvent) {
        if let Some(turn) = st.current.as_ref() {
            let _ = turn.tx.send(event);
        }
        self.end_turn(st, false, false);
    }

    fn close(&self) {
        let mut st = lock(&self.state);
        if st.closed {
            return;
        }
        st.closed = true;
        self.end_turn(&mut st, false, true);
        drop(st);
        kill_tree(self.pid);
        if let Ok(mut stdin) = self.stdin.try_lock() {
            *stdin = None;
        }
    }

    /// 프로세스가 끝났다 — 기다리던 명령은 실패로, 도는 턴은 세션 끝으로
    fn ended(&self, cause: String) {
        let mut st = lock(&self.state);
        if !st.alive {
            return;
        }
        st.alive = false;
        for (_, waiter) in st.waiting.drain() {
            let _ = waiter.send(Err(cause.clone()));
        }
        if st.current.as_ref().is_some_and(|t| t.canceled) {
            return self.end_turn(&mut st, false, true);
        }
        let stderr = st.stderr.trim().to_string();
        let detail = if stderr.is_empty() { cause } else { stderr };
        self.fail(
            &mut st,
            EngineEvent::Fail {
                reason: FailReason::SessionDied,
                detail,
            },
        );
    }

    /// 턴의 생각 깊이로 맞춘다 — 기본(None)으로 되돌리면 pi 가 처음 연 단계로. 처음 바꾸기 전에 그 단계를 물어 둔다
    async fn set_effort(&self, next: Option<String>) -> Result<(), String> {
        let (current, opened) = {
            let st = lock(&self.state);
            (st.effort.clone(), st.opened_effort.clone())
        };
        if next == current {
            return Ok(());
        }
        let opened = if current.is_none() {
            // 못 물어도 바꾸는 것은 막지 않는다 — 되돌릴 단계만 모른다
            let state = self.request(json!({"type": "get_state"})).await.ok();
            let level = state
                .as_ref()
                .and_then(|s| s.get("thinkingLevel"))
                .and_then(Value::as_str)
                .map(str::to_string);
            lock(&self.state).opened_effort = level.clone();
            level
        } else {
            opened
        };
        let Some(level) = next.clone().or(opened) else {
            return Ok(());
        };
        self.request(json!({"type": "set_thinking_level", "level": level}))
            .await?;
        lock(&self.state).effort = next;
        Ok(())
    }

    /// 모델·생각 깊이를 바꾸고 질문을 보낸다
    async fn start(self: Arc<Self>, turn_id: u64, turn: SessionTurn) {
        let change = {
            let st = lock(&self.state);
            turn.model.clone().filter(|m| st.model.as_ref() != Some(m))
        };
        if let Some(model) = change {
            let (provider, id) = model.split_once('/').unwrap_or(("", model.as_str()));
            let reply = self
                .request(json!({"type": "set_model", "provider": provider, "modelId": id}))
                .await;
            let mut st = lock(&self.state);
            match reply {
                Ok(_) => {
                    st.model = Some(model.clone());
                    // pi 는 모델을 바꾸며 생각 깊이를 그 모델 기본으로 다시 잡는다 — 맞춘 단계·처음 단계를 잊고 아래에서 다시 맞춘다
                    st.effort = None;
                    st.opened_effort = None;
                }
                Err(detail) => {
                    if st.current.as_ref().is_some_and(|t| t.id == turn_id) {
                        self.fail(
                            &mut st,
                            EngineEvent::Fail {
                                reason: FailReason::Engine,
                                detail,
                            },
                        );
                    }
                    return;
                }
            }
        }
        // 모델 다음에 — set_model 이 생각 깊이를 덮으므로
        if let Err(detail) = self.set_effort(turn.effort.clone()).await {
            let mut st = lock(&self.state);
            if st.current.as_ref().is_some_and(|t| t.id == turn_id) {
                self.fail(
                    &mut st,
                    EngineEvent::Fail {
                        reason: FailReason::Engine,
                        detail,
                    },
                );
            }
            return;
        }
        {
            let mut st = lock(&self.state);
            let Some(current) = st.current.as_mut().filter(|t| t.id == turn_id) else {
                return;
            };
            if current.canceled {
                return self.end_turn(&mut st, false, true);
            }
            current.sent = true;
        }
        let images: Vec<Value> = turn
            .images
            .iter()
            .map(|i| json!({"type": "image", "data": i.data, "mimeType": i.media_type}))
            .collect();
        let mut prompt = json!({"type": "prompt", "message": turn.prompt});
        if !images.is_empty() {
            prompt["images"] = Value::Array(images);
        }
        let reply = self.request(prompt).await;
        let mut st = lock(&self.state);
        if !st.current.as_ref().is_some_and(|t| t.id == turn_id) {
            return;
        }
        match reply {
            // 확장 명령이 처리했다 — 돌 것이 없다
            Ok(data) if data.get("disposition").and_then(Value::as_str) == Some("handled") => {
                self.end_turn(&mut st, true, false)
            }
            Ok(_) => {}
            Err(detail) if st.alive => self.fail(
                &mut st,
                EngineEvent::Fail {
                    reason: FailReason::Engine,
                    detail,
                },
            ),
            // 프로세스가 끝났다 — 끝은 ended 가 알렸다
            Err(_) => {}
        }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        // 이미 거둔 프로세스의 pid 는 다른 프로그램에 다시 쓰였을 수 있다
        let st = lock(&self.state);
        if !st.closed && st.alive {
            kill_tree(self.pid);
        }
    }
}

impl ChatSession for PiSession {
    fn alive(&self) -> bool {
        let st = lock(&self.inner.state);
        st.alive && !st.closed
    }

    fn busy(&self) -> bool {
        lock(&self.inner.state).current.is_some()
    }

    fn turn(&self, turn: SessionTurn) -> UnboundedReceiver<EngineEvent> {
        let (tx, rx) = mpsc::unbounded_channel();
        let mut st = lock(&self.inner.state);
        let failed = |reason: FailReason, detail: String| {
            let _ = tx.send(EngineEvent::Fail { reason, detail });
            let _ = tx.send(EngineEvent::Done {
                ok: false,
                canceled: false,
            });
        };
        if !st.alive || st.closed {
            let detail = self
                .inner
                .spawn_error
                .clone()
                .unwrap_or_else(|| st.stderr.trim().to_string());
            let reason = if self.inner.spawn_error.is_some() {
                FailReason::SessionStartFailed
            } else {
                FailReason::SessionDied
            };
            failed(reason, detail);
            return rx;
        }
        if st.current.is_some() {
            failed(FailReason::SessionBusy, String::new());
            return rx;
        }
        st.next_turn += 1;
        let turn_id = st.next_turn;
        st.parser = PiParser::default();
        st.current = Some(Turn {
            id: turn_id,
            tx: tx.clone(),
            mode: turn.mode,
            readonly: turn.readonly,
            sent: false,
            canceled: false,
            error: None,
        });
        drop(st);
        self.inner
            .runtime
            .spawn(Arc::clone(&self.inner).start(turn_id, turn));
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
        if !turn.sent {
            return self.inner.end_turn(&mut st, false, true);
        }
        // 승인 카드를 기다리던 도구는 거절로 풀어야 멈춤이 닿는다
        let asking: Vec<String> = st.asking.drain().collect();
        drop(st);
        for id in asking {
            self.inner.reply(&id, false);
        }
        let me = Arc::clone(&self.inner);
        self.inner.runtime.spawn(async move {
            if let Err(err) = me.request(json!({"type": "abort"})).await {
                eprintln!("[doki] pi abort failed: {err}");
            }
        });
    }

    fn respond(&self, id: &str, allow: bool) {
        if lock(&self.inner.state).asking.remove(id) {
            self.inner.reply(id, allow);
        }
    }

    fn commands(&self) -> BoxFuture<'static, Vec<ChatSkill>> {
        Box::pin(async { Vec::new() })
    }

    fn close(&self) {
        self.inner.close();
    }
}
