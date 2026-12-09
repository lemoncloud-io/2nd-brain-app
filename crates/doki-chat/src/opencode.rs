//! opencode 채팅 세션 — `opencode serve` 하나를 대화 내내 켜 두고 HTTP 로 묻고 SSE(`/event`)로 진행을 받는다.
//! 서버는 127.0.0.1·세션마다 무작위 비밀번호(Basic `opencode:<비밀번호>`)로만 연다 — 같은 PC 의 다른 프로그램이 보관함 도구를 부르지 않게.
//! `--port 0` 은 비어 있으면 4096, 아니면 무작위 — 포트는 stdout 의 `listening on` 줄에서 읽는다.
//! 이벤트는 모든 세션 것이 한 줄기로 온다 — 이 대화의 sessionID 만 본다. 턴의 끝은 `session.idle`.
//! 조각(`message.part.delta`)은 생각·글이 같은 `field: "text"` 로 와서 partID 로 가른다(`message.part.updated` 가 종류를 먼저 알린다).
//! 승인은 `permission.asked` → 모드대로 앱이 답하거나 승인 카드 → `/permission/<id>/reply`. 실측: opencode 1.19.0(2026-12-08).
//!
//! ui-hangul-ignore: 개발자 주석

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader as StdBufReader};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use base64::Engine as _;
use doki_engine::local::take_local_models;
use doki_engine::opencode::{
    OPENCODE_AGENT, OPENCODE_CONFIG_ENV, OPENCODE_NO_PROJECT_CONFIG_ENV, opencode_chat_config,
    opencode_tool_name, with_local_provider,
};
use doki_engine::process::kill_tree;
use doki_engine::stream::oneshot_target;
use doki_engine::{EngineEvent, FailReason};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdout, Command};
use tokio::runtime::Handle;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::sync::{OnceCell, watch};

use crate::pi::inside_vault;
use crate::session::{
    BoxFuture, ChatPermissionMode, ChatSession, ChatSkill, SessionSpec, SessionTurn,
};

const STDERR_TAIL: usize = 2000;
/// 서버 비밀번호를 싣는 환경 변수
pub const OPENCODE_PASSWORD_ENV: &str = "OPENCODE_SERVER_PASSWORD";
/// HTTP 요청 하나의 상한 — 질문은 바로 받고(`prompt_async`) 진행은 SSE 로 온다
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone)]
pub struct OpencodeSessionOptions {
    /// `listening on` 줄을 기다리는 시간 — 넘으면 세션 시작 실패
    pub start_timeout: Duration,
}

impl Default for OpencodeSessionOptions {
    fn default() -> Self {
        Self {
            start_timeout: Duration::from_secs(10),
        }
    }
}

/// `opencode serve` 인자 — 밖에서 붙지 못하게 127.0.0.1 에만 연다
pub fn opencode_serve_args() -> Vec<String> {
    ["serve", "--port", "0", "--hostname", "127.0.0.1"]
        .map(String::from)
        .to_vec()
}

/// stdout 한 줄에서 서버 주소 — `opencode server listening on http://127.0.0.1:4096`
pub fn listening_url(line: &str) -> Option<String> {
    let rest = line.split("listening on ").nth(1)?;
    let url = rest.split_whitespace().next()?;
    url.starts_with("http://127.0.0.1:")
        .then(|| url.trim_end_matches('/').to_string())
}

/// 승인 요청에 앱이 바로 답할 수 있으면 그 답 — None 이면 사람에게 묻는다. `edit` 는 보관함 안일 때만 `edits` 가 묻지 않는다
pub fn auto_reply(
    permission: &str,
    mode: ChatPermissionMode,
    readonly: bool,
    in_vault: bool,
) -> Option<bool> {
    if readonly {
        return Some(false);
    }
    match mode {
        ChatPermissionMode::All => Some(true),
        ChatPermissionMode::Edits if permission == "edit" && in_vault => Some(true),
        _ => None,
    }
}

struct Turn {
    id: u64,
    tx: UnboundedSender<EngineEvent>,
    mode: ChatPermissionMode,
    readonly: bool,
    sent: bool,
    canceled: bool,
    error: Option<String>,
}

#[derive(Default)]
struct State {
    current: Option<Turn>,
    next_turn: u64,
    alive: bool,
    closed: bool,
    /// 프로세스를 거뒀다 — 그 뒤로는 pid 로 아무것도 끄지 않는다
    exited: bool,
    stderr: String,
    /// partID → 종류(text·reasoning·tool…) — 조각이 어느 쪽인지 가른다
    parts: HashMap<String, String>,
    /// 다 알린 part — 같은 part 의 갱신이 여러 번 온다
    told: HashSet<String>,
    /// 사람이 쓴 메시지 — 그 part 는 알리지 않는다
    user_messages: HashSet<String>,
    asking: HashSet<String>,
}

struct Server {
    base: String,
    session: String,
}

struct Inner {
    state: Mutex<State>,
    pid: Option<u32>,
    spawn_error: Option<String>,
    password: String,
    vault: PathBuf,
    system: String,
    model: Option<String>,
    url: watch::Receiver<Option<String>>,
    server: OnceCell<Result<Server, String>>,
    options: OpencodeSessionOptions,
    runtime: Handle,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct OpencodeSession {
    inner: Arc<Inner>,
}

/// 세션을 연다 — 서버를 바로 띄우고 opencode 세션은 첫 턴에서 만든다. tokio 런타임 안에서 불러야 한다
pub fn open_opencode_session(
    spec: SessionSpec,
    options: OpencodeSessionOptions,
) -> Arc<dyn ChatSession> {
    let password = uuid::Uuid::new_v4().simple().to_string();
    let mut env = spec.env.clone();
    let local = take_local_models(&mut env);
    env.retain(|(k, _)| {
        ![
            OPENCODE_CONFIG_ENV,
            OPENCODE_NO_PROJECT_CONFIG_ENV,
            OPENCODE_PASSWORD_ENV,
        ]
        .contains(&k.as_str())
    });
    env.push((
        OPENCODE_CONFIG_ENV.into(),
        with_local_provider(&opencode_chat_config(&spec.mcp), local.as_ref()),
    ));
    // 보관함 안의 opencode 설정·플러그인은 읽지 않는다(원샷과 같은 까닭)
    env.push((OPENCODE_NO_PROJECT_CONFIG_ENV.into(), "1".into()));
    env.push((OPENCODE_PASSWORD_ENV.into(), password.clone()));
    let mut cmd = Command::new(&spec.cli);
    cmd.args(opencode_serve_args())
        .current_dir(&spec.vault_dir)
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    cmd.process_group(0);
    #[cfg(windows)]
    cmd.creation_flags(doki_engine::process::CREATE_NO_WINDOW);
    let (mut child, spawn_error) = match cmd.spawn() {
        Ok(child) => (Some(child), None),
        Err(err) => (None, Some(err.to_string())),
    };
    let pipes = child.as_mut().map(|c| (c.stdout.take(), c.stderr.take()));
    let (stdout, stderr) = pipes.unwrap_or((None, None));
    let (url_tx, url_rx) = watch::channel(None);
    let inner = Arc::new(Inner {
        state: Mutex::new(State {
            alive: child.is_some(),
            ..State::default()
        }),
        pid: child.as_ref().and_then(Child::id),
        spawn_error,
        password,
        vault: spec.vault_dir.clone(),
        system: spec.system.clone(),
        model: spec.model.clone(),
        url: url_rx,
        server: OnceCell::new(),
        options,
        runtime: Handle::current(),
    });
    if let Some(stderr) = stderr {
        tokio::spawn(keep_stderr(Arc::downgrade(&inner), stderr));
    }
    if let (Some(child), Some(stdout)) = (child, stdout) {
        tokio::spawn(read_loop(Arc::downgrade(&inner), child, stdout, url_tx));
    }
    Arc::new(OpencodeSession { inner })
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

/// stdout 은 주소 한 줄만 본다(나머지는 플러그인 소음) — 프로세스가 끝나면 세션 끝
async fn read_loop(
    inner: Weak<Inner>,
    mut child: Child,
    stdout: ChildStdout,
    url: watch::Sender<Option<String>>,
) {
    let mut lines = BufReader::new(stdout).lines();
    let status = loop {
        tokio::select! {
            line = lines.next_line() => match line {
                Ok(Some(line)) => {
                    if url.borrow().is_none()
                        && let Some(found) = listening_url(&line)
                    {
                        let _ = url.send(Some(found));
                    }
                }
                _ => break child.wait().await,
            },
            status = child.wait() => break status,
        }
    };
    let cause = match status {
        Ok(status) => match status.code() {
            Some(code) => format!("opencode exited ({code})"),
            None => "opencode exited (signal)".to_string(),
        },
        Err(err) => err.to_string(),
    };
    if let Some(inner) = inner.upgrade() {
        lock(&inner.state).exited = true;
        inner.ended(FailReason::SessionDied, cause);
    }
}

fn agent(timeout: Option<Duration>) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(timeout)
        // 127.0.0.1 서버다 — 시스템 프록시(HTTP_PROXY 등)로 보내면 비밀번호가 새고 닿지도 않는다
        .proxy(None)
        .http_status_as_error(false)
        .build()
        .into()
}

impl Inner {
    fn auth(&self) -> String {
        let token =
            base64::engine::general_purpose::STANDARD.encode(format!("opencode:{}", self.password));
        format!("Basic {token}")
    }

    /// POST 하나 — blocking 스레드에서. 2xx 가 아니면 Err(상태·본문)
    async fn post(&self, base: &str, path: &str, body: Value) -> Result<Value, String> {
        let url = format!("{base}{path}");
        let path = path.to_string();
        let auth = self.auth();
        let call = tokio::task::spawn_blocking(move || {
            let mut response = agent(Some(REQUEST_TIMEOUT))
                .post(&url)
                .header("Authorization", &auth)
                .header("Content-Type", "application/json")
                .send(body.to_string())
                .map_err(|err| err.to_string())?;
            let status = response.status().as_u16();
            let text = response.body_mut().read_to_string().unwrap_or_default();
            if !(200..300).contains(&status) {
                return Err(format!(
                    "opencode {path} answered {status}: {}",
                    text.trim()
                ));
            }
            Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
        });
        call.await.unwrap_or_else(|err| Err(err.to_string()))
    }

    /// 서버 주소를 기다려 opencode 세션을 만들고 이벤트 줄기를 연다 — 한 번만
    async fn server(self: &Arc<Self>) -> Result<(String, String), String> {
        let ready = self
            .server
            .get_or_init(|| async {
                let mut url = self.url.clone();
                let base = tokio::time::timeout(self.options.start_timeout, async {
                    loop {
                        if let Some(found) = url.borrow_and_update().clone() {
                            return Some(found);
                        }
                        if url.changed().await.is_err() {
                            return None;
                        }
                    }
                })
                .await;
                let base = match base {
                    Ok(Some(base)) => base,
                    Ok(None) => return Err(self.stderr_or("opencode exited before it listened")),
                    Err(_) => return Err(self.stderr_or("opencode did not say where it listens")),
                };
                let created = self.post(&base, "/session", json!({})).await?;
                let session = created
                    .get("id")
                    .and_then(Value::as_str)
                    .ok_or("opencode returned no session id")?
                    .to_string();
                self.listen(&base, &session).await?;
                Ok(Server { base, session })
            })
            .await;
        match ready {
            Ok(server) => Ok((server.base.clone(), server.session.clone())),
            Err(err) => Err(err.clone()),
        }
    }

    fn stderr_or(&self, cause: &str) -> String {
        let st = lock(&self.state);
        let stderr = st.stderr.trim();
        if stderr.is_empty() {
            cause.to_string()
        } else {
            stderr.to_string()
        }
    }

    /// SSE 를 blocking 스레드에서 읽어 이벤트마다 넘긴다 — 줄기가 끊기면 세션 끝(다음 질문에 새로 띄운다).
    /// 첫 이벤트(`server.connected`)가 와야 돌아온다 — opencode 는 지난 이벤트를 다시 주지 않아, 붙기 전에 보낸 질문의 끝을 놓친다
    async fn listen(self: &Arc<Self>, base: &str, session: &str) -> Result<(), String> {
        let (tx, mut rx) = mpsc::unbounded_channel::<Option<Value>>();
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel::<Result<(), String>>();
        let url = format!("{base}/event");
        let auth = self.auth();
        std::thread::spawn(move || {
            let mut ready = Some(ready_tx);
            let response = agent(None).get(&url).header("Authorization", &auth).call();
            match response {
                Ok(mut response) if response.status().is_success() => {
                    let reader = StdBufReader::new(response.body_mut().as_reader());
                    let mut data = String::new();
                    for line in reader.lines() {
                        let Ok(line) = line else { break };
                        if let Some(rest) = line.strip_prefix("data:") {
                            data.push_str(rest.trim_start());
                        } else if line.is_empty() && !data.is_empty() {
                            if let Some(ready) = ready.take() {
                                let _ = ready.send(Ok(()));
                            }
                            if let Ok(value) = serde_json::from_str::<Value>(&data)
                                && tx.send(Some(value)).is_err()
                            {
                                return;
                            }
                            data.clear();
                        }
                    }
                }
                Ok(response) => {
                    if let Some(ready) = ready.take() {
                        let _ = ready.send(Err(format!(
                            "opencode /event answered {}",
                            response.status().as_u16()
                        )));
                    }
                }
                Err(err) => {
                    if let Some(ready) = ready.take() {
                        let _ = ready.send(Err(err.to_string()));
                    }
                }
            }
            let _ = tx.send(None);
        });
        let me = Arc::downgrade(self);
        let session = session.to_string();
        self.runtime.spawn(async move {
            while let Some(event) = rx.recv().await {
                let Some(me) = me.upgrade() else { return };
                match event {
                    Some(value) => me.on_event(&session, &value),
                    None => {
                        return me.ended(
                            FailReason::SessionDied,
                            "opencode event stream closed".into(),
                        );
                    }
                }
            }
        });
        match tokio::time::timeout(self.options.start_timeout, ready_rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err("opencode event stream closed".into()),
            Err(_) => Err("opencode event stream did not open".into()),
        }
    }

    fn on_event(self: &Arc<Self>, session: &str, event: &Value) {
        let props = event.get("properties").unwrap_or(&Value::Null);
        let of = |v: &Value| {
            v.get("sessionID")
                .and_then(Value::as_str)
                .map(str::to_string)
        };
        let sid = of(props)
            .or_else(|| props.get("info").and_then(of))
            .or_else(|| props.get("part").and_then(of));
        if sid.as_deref() != Some(session) {
            return;
        }
        let kind = event
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let mut st = lock(&self.state);
        match kind {
            "message.updated" => {
                let info = props.get("info").unwrap_or(&Value::Null);
                let id = info
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                match info.get("role").and_then(Value::as_str) {
                    Some("user") => {
                        st.user_messages.insert(id);
                    }
                    Some("assistant") => {
                        if let Some(error) = info.get("error").filter(|e| !e.is_null()) {
                            set_error(&mut st, error);
                        }
                    }
                    _ => {}
                }
            }
            "message.part.updated" => {
                self.on_part(&mut st, props.get("part").unwrap_or(&Value::Null))
            }
            "message.part.delta" => {
                let part = props
                    .get("partID")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let delta = props
                    .get("delta")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let field = props.get("field").and_then(Value::as_str);
                if delta.is_empty() || field != Some("text") {
                    return;
                }
                let event = match st.parts.get(part).map(String::as_str) {
                    Some("reasoning") => EngineEvent::ThinkingDelta { text: delta.into() },
                    Some("text") => EngineEvent::TextDelta { text: delta.into() },
                    _ => return,
                };
                send(&st, event);
            }
            "permission.asked" => {
                drop(st);
                self.on_permission(props);
            }
            "session.error" => {
                if let Some(error) = props.get("error").filter(|e| !e.is_null()) {
                    set_error(&mut st, error);
                }
            }
            "session.idle" => self.settle(&mut st),
            _ => {}
        }
    }

    fn on_part(&self, st: &mut State, part: &Value) {
        let str_of = |key: &str| part.get(key).and_then(Value::as_str).unwrap_or_default();
        let (id, kind, message) = (str_of("id"), str_of("type"), str_of("messageID"));
        if id.is_empty() || st.user_messages.contains(message) {
            return;
        }
        st.parts.insert(id.to_string(), kind.to_string());
        if st.told.contains(id) {
            return;
        }
        let event = match kind {
            // 블록이 끝났다(time.end) — 조각을 이은 글이 한 번 더 온다
            "text" | "reasoning" => {
                let ended = part
                    .get("time")
                    .and_then(|t| t.get("end"))
                    .is_some_and(|e| !e.is_null());
                let text = str_of("text");
                if !ended || text.trim().is_empty() {
                    return;
                }
                if kind == "text" {
                    EngineEvent::Text { text: text.into() }
                } else {
                    EngineEvent::Thinking { text: text.into() }
                }
            }
            // 도구는 입력이 찬 뒤(running 부터) 한 번
            "tool" => {
                let state = part.get("state").unwrap_or(&Value::Null);
                let status = state.get("status").and_then(Value::as_str);
                if !matches!(status, Some("running" | "completed" | "error")) {
                    return;
                }
                let input = state.get("input");
                let target = input
                    .and_then(|i| i.get("filePath"))
                    .and_then(Value::as_str)
                    .map_or_else(|| oneshot_target(input), str::to_string);
                let name = opencode_tool_name(str_of("tool")).to_string();
                st.told.insert(id.to_string());
                send(
                    st,
                    EngineEvent::Tool {
                        name: name.clone(),
                        target: target.clone(),
                    },
                );
                if matches!(name.as_str(), "Write" | "Edit" | "MultiEdit") && !target.is_empty() {
                    send(st, EngineEvent::FileChange { path: target });
                }
                return;
            }
            _ => return,
        };
        st.told.insert(id.to_string());
        send(st, event);
    }

    fn on_permission(self: &Arc<Self>, props: &Value) {
        let Some(id) = props.get("id").and_then(Value::as_str) else {
            return;
        };
        let permission = props
            .get("permission")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let path = props
            .get("metadata")
            .and_then(|m| m.get("filepath"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        let patterns: Vec<&str> = props
            .get("patterns")
            .and_then(Value::as_array)
            .map(|p| p.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let mut st = lock(&self.state);
        let decided = match st.current.as_ref() {
            Some(turn) if !turn.canceled => auto_reply(
                permission,
                turn.mode,
                turn.readonly,
                inside_vault(&self.vault, path),
            ),
            _ => Some(false),
        };
        if let Some(allow) = decided {
            drop(st);
            return self.reply(id, allow);
        }
        st.asking.insert(id.to_string());
        let tool = match permission {
            "edit" => "Edit".to_string(),
            "bash" => "Bash".to_string(),
            other => other.to_string(),
        };
        let target = if path.is_empty() {
            patterns.join(" ")
        } else {
            path.to_string()
        };
        send(
            &st,
            EngineEvent::Permission {
                id: id.to_string(),
                tool,
                target,
                rule: None,
            },
        );
    }

    fn reply(self: &Arc<Self>, id: &str, allow: bool) {
        let me = Arc::clone(self);
        let id = id.to_string();
        self.runtime.spawn(async move {
            let Ok((base, _)) = me.server().await else {
                return;
            };
            let reply = if allow { "once" } else { "reject" };
            if let Err(err) = me
                .post(
                    &base,
                    &format!("/permission/{id}/reply"),
                    json!({"reply": reply}),
                )
                .await
            {
                eprintln!("[doki] opencode permission reply failed: {err}");
            }
        });
    }

    fn settle(&self, st: &mut State) {
        let Some(turn) = st.current.as_ref() else {
            return;
        };
        if !turn.sent {
            return;
        }
        match (turn.canceled, turn.error.clone()) {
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

    fn end_turn(&self, st: &mut State, ok: bool, canceled: bool) {
        st.asking.clear();
        // 끝난 턴의 part·메시지는 다시 오지 않는다 — 긴 대화에서 쌓이지 않게
        st.parts.clear();
        st.told.clear();
        st.user_messages.clear();
        if let Some(turn) = st.current.take() {
            let _ = turn.tx.send(EngineEvent::Done { ok, canceled });
        }
    }

    fn fail(&self, st: &mut State, event: EngineEvent) {
        send(st, event);
        self.end_turn(st, false, false);
    }

    fn close(&self) {
        let mut st = lock(&self.state);
        if st.closed {
            return;
        }
        st.closed = true;
        self.end_turn(&mut st, false, true);
        let exited = st.exited;
        drop(st);
        // 이미 거둔 프로세스의 pid 는 다른 프로그램에 다시 쓰였을 수 있다
        if !exited {
            kill_tree(self.pid);
        }
    }

    /// 프로세스가 끝났거나 이벤트 줄기가 끊겼다 — 도는 턴은 실패로, 세션은 죽은 것으로(풀이 다시 연다)
    fn ended(&self, reason: FailReason, cause: String) {
        let mut st = lock(&self.state);
        if !st.alive {
            return;
        }
        st.alive = false;
        let canceled = st.current.as_ref().is_some_and(|t| t.canceled);
        if canceled || st.closed {
            self.end_turn(&mut st, false, true);
        } else {
            let stderr = st.stderr.trim().to_string();
            let detail = if stderr.is_empty() { cause } else { stderr };
            self.fail(&mut st, EngineEvent::Fail { reason, detail });
        }
        let kill = !st.exited && !st.closed;
        drop(st);
        // 줄기만 끊겼거나 시작에 실패했으면 서버가 남는다 — 끈다
        if kill {
            kill_tree(self.pid);
        }
    }

    async fn start(self: Arc<Self>, turn_id: u64, turn: SessionTurn) {
        let server = self.server().await;
        let (base, session) = match server {
            Ok(server) => server,
            // 세션은 다시 쓰지 않는다(실패가 OnceCell 에 남는다) — 죽은 것으로 두면 풀이 다음 질문에 새로 띄운다
            Err(detail) => return self.ended(FailReason::SessionStartFailed, detail),
        };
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
        let mut parts = vec![json!({"type": "text", "text": turn.prompt})];
        parts.extend(turn.images.iter().map(|i| {
            json!({"type": "file", "mime": i.media_type, "url": format!("data:{};base64,{}", i.media_type, i.data)})
        }));
        let mut body = json!({"agent": OPENCODE_AGENT, "parts": parts});
        if !self.system.trim().is_empty() {
            body["system"] = json!(self.system);
        }
        if let Some((provider, model)) = turn
            .model
            .as_ref()
            .or(self.model.as_ref())
            .and_then(|m| m.split_once('/'))
        {
            body["model"] = json!({"providerID": provider, "modelID": model});
        }
        // 생각 깊이 — opencode 는 provider 의 variant 로 받는다. 고르지 않았으면 싣지 않아 모델 기본으로 돈다
        if let Some(variant) = &turn.effort {
            body["variant"] = json!(variant);
        }
        let sent = self
            .post(&base, &format!("/session/{session}/prompt_async"), body)
            .await;
        // 질문이 닿기 전에 누른 멈춤 — 그때 보낸 abort 가 질문보다 먼저 닿았을 수 있다
        let abort_again = {
            let mut st = lock(&self.state);
            let Some(current) = st.current.as_ref().filter(|t| t.id == turn_id) else {
                return;
            };
            match sent {
                Err(detail) if st.alive => {
                    self.fail(
                        &mut st,
                        EngineEvent::Fail {
                            reason: FailReason::Engine,
                            detail,
                        },
                    );
                    false
                }
                Ok(_) => current.canceled,
                Err(_) => false,
            }
        };
        if abort_again
            && let Err(err) = self
                .post(&base, &format!("/session/{session}/abort"), json!({}))
                .await
        {
            eprintln!("[doki] opencode abort failed: {err}");
        }
    }
}

fn send(st: &State, event: EngineEvent) {
    if let Some(turn) = st.current.as_ref() {
        let _ = turn.tx.send(event);
    }
}

fn set_error(st: &mut State, error: &Value) {
    let message = error
        .get("data")
        .and_then(|d| d.get("message"))
        .and_then(Value::as_str)
        .or_else(|| error.get("name").and_then(Value::as_str))
        .unwrap_or_default()
        .to_string();
    if let Some(turn) = st.current.as_mut()
        // 멈춤이 부른 중단은 실패가 아니다
        && !turn.canceled
    {
        turn.error = Some(message);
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

impl ChatSession for OpencodeSession {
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
            let (reason, detail) = match &self.inner.spawn_error {
                Some(err) => (FailReason::SessionStartFailed, err.clone()),
                None => (FailReason::SessionDied, st.stderr.trim().to_string()),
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
        let asking: Vec<String> = st.asking.drain().collect();
        drop(st);
        for id in asking {
            self.inner.reply(&id, false);
        }
        let me = Arc::clone(&self.inner);
        self.inner.runtime.spawn(async move {
            let Ok((base, session)) = me.server().await else {
                return;
            };
            if let Err(err) = me
                .post(&base, &format!("/session/{session}/abort"), json!({}))
                .await
            {
                eprintln!("[doki] opencode abort failed: {err}");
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
