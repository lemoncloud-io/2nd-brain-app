//! Claude 채팅 세션 — 사용자 PC 의 claude 를 stream-json 입력 모드로 대화 내내 켜 두고 턴을 넣는다
//! (Electron 판 `claude-session.ts` 가 Agent SDK `query()` 로 하던 일을 [`ClaudeControl`] 로 직접).
//! - 읽기 전용 턴: 허용 규칙(사용자·보관함 settings)보다 먼저 도는 PreToolUse 훅이 읽기 도구·앱 MCP 밖을 거절한다.
//!   can_use_tool 은 허용 규칙에 걸린 도구에는 오지 않는다(실측 claude 2.1.309: 보관함 allow Write 면 묻지 않고 써졌다).
//! - 쓰는 턴: 허용 규칙 밖 도구는 승인 카드(`permission`)로 묻고 답을 기다린다 — 기다리는 동안은 시간 제한을 세지 않는다.
//! - 끝: 턴마다 `done` 하나. 세션을 닫으면 승인을 기다리던 턴도 취소로 끝난다.
//!
//! ui-hangul-ignore: AI 에게 보내는 거절 사유·개발자 주석

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use doki_engine::claude::{ClaudeControl, ClaudeOptions, Decision, pre_tool_use_hooks};
use doki_engine::mcp::claude_mcp_args;
use doki_engine::process::kill_tree;
use doki_engine::{EngineEvent, FailReason};
use serde_json::{Value, json};
use tokio::runtime::Handle;
use tokio::sync::OnceCell;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::task::JoinHandle;

use crate::session::{BoxFuture, ChatSession, ChatSkill, SessionSpec, SessionTurn};
use crate::types::ChatImage;

const WEB_TOOLS: [&str; 2] = ["WebFetch", "WebSearch"];
const READ_TOOLS: [&str; 5] = ["Read", "Glob", "Grep", "WebFetch", "WebSearch"];
/// 답할 화면이 없는 도구
const DISALLOWED: [&str; 3] = ["AskUserQuestion", "EnterPlanMode", "ExitPlanMode"];

const NO_TURN_DENIED: &str = "도는 질문이 없다";
const STOPPED_DENIED: &str = "멈췄다";
const USER_DENIED: &str = "사용자가 이 도구 사용을 허용하지 않았다";
const READONLY_DENIED: &str = "지금은 읽기 전용이다 — 파일을 바꾸거나 명령을 실행하지 않는다";

/// 승인 카드는 사람이 볼 때까지 기다린다 — control 층의 승인 시간 제한은 사실상 끈다
const NO_PERMISSION_TIMEOUT: Duration = Duration::from_secs(30 * 24 * 60 * 60);

#[derive(Debug, Clone, Copy)]
pub struct ClaudeSessionOptions {
    /// 턴 하나가 아무 출력 없이 이만큼 지나면 멈춘다(승인 대기 중은 세지 않는다)
    pub turn_timeout: Duration,
    /// 멈추라고 한 뒤 이만큼 지나도 턴이 안 끝나면 프로세스째 끈다
    pub interrupt_grace: Duration,
    /// initialize·권한 모드·모델 요청의 답을 기다리는 시간 — 느린 MCP 서버가 initialize 를 늦춘다
    pub control_timeout: Duration,
}

impl Default for ClaudeSessionOptions {
    fn default() -> Self {
        Self {
            turn_timeout: Duration::from_secs(10 * 60),
            interrupt_grace: Duration::from_secs(10),
            control_timeout: Duration::from_secs(120),
        }
    }
}

/// `--append-system-prompt-file` 을 처음 지원한 Claude CLI 버전 — 2.0.32 는 옵션을 모르고 2.0.33 은 안다(npm 실측)
const PROMPT_FILE_MIN_CLI: &str = "2.0.33";

/// 시작 실패 stderr 가 이 옵션을 모른다는 뜻이면 필요한 최소 버전을 한 줄 덧붙인다. 아니면 그대로
pub fn with_prompt_file_hint(stderr: &str) -> String {
    if stderr.contains("unknown option") && stderr.contains("append-system-prompt-file") {
        format!("{stderr}\nUpdate the Claude CLI to {PROMPT_FILE_MIN_CLI} or later.")
    } else {
        stderr.to_string()
    }
}

/// Windows 에서 `.cmd`·`.bat` 이 CLI 면 줄바꿈이 든 인자는 Rust 가 띄우기를 거절한다(`batch file arguments are invalid`) —
/// 그때만 시스템 프롬프트를 파일로 넘긴다. 다른 플랫폼·`.exe` 는 인자 그대로
pub fn needs_prompt_file(cli: &Path, system: &str, windows: bool) -> bool {
    let batch = cli
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    windows && batch && system.contains(['\n', '\r'])
}

/// 임시 파일 이름이 겹칠 때 다른 번호로 다시 시도하는 횟수
const WRITE_TRIES: usize = 3;

/// 시스템 프롬프트를 담은 임시 파일 — 세션 하나가 하나씩 쥐고, 세션이 버려질 때 지운다(Drop).
/// CLI 가 이 파일을 시작 때 한 번만 읽는지 세션 중에도 읽는지 몰라서 세션이 사는 동안은 지우지 않는다.
/// 이름은 프로세스 id + 세션마다 늘어나는 번호라 세션끼리 겹치지 않는다
#[derive(Debug)]
pub struct PromptFile(PathBuf);

impl PromptFile {
    /// 쓰기가 끝난 뒤에야 반환한다 — CLI 는 그 뒤에 띄우므로 쓰는 도중에 읽히지 않는다. 못 쓰면 None
    /// (인자로 보내 CLI 의 오류를 그대로 보인다). 앱이 강제 종료되면 Drop 이 돌지 않아 임시 폴더에 파일이 남을 수 있다
    pub(crate) fn write(system: &str) -> Option<Self> {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        Self::write_in(&std::env::temp_dir(), system, &SEQ)
    }

    /// 이름이 이미 있으면(`AlreadyExists`) 번호를 바꿔 최대 [`WRITE_TRIES`] 번 시도한다
    pub fn write_in(dir: &Path, system: &str, seq: &AtomicU64) -> Option<Self> {
        for _ in 0..WRITE_TRIES {
            let name = format!(
                "doki-chat-system-prompt-{}-{}.txt",
                std::process::id(),
                seq.fetch_add(1, Ordering::Relaxed)
            );
            let path = dir.join(name);
            let mut file = match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(file) => file,
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return None,
            };
            return match file.write_all(system.as_bytes()) {
                Ok(()) => Some(Self(path)),
                Err(_) => {
                    drop(file);
                    let _ = std::fs::remove_file(&path);
                    None
                }
            };
        }
        None
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for PromptFile {
    fn drop(&mut self) {
        // 지우기 실패는 오류로 올리지 않는다
        if let Err(err) = std::fs::remove_file(&self.0)
            && err.kind() != std::io::ErrorKind::NotFound
        {
            eprintln!("[doki] could not remove the chat prompt file: {err}");
        }
    }
}

/// 세션 CLI 인자와 (필요하면) 시스템 프롬프트 파일 — 플랫폼 값을 인자로 받는다.
/// 파일이 필요 없거나 못 쓰면 인자는 [`session_args`] 와 같다.
/// 이 옵션(`--append-system-prompt-file`)을 모르는 CLI 버전에서는 여전히 시작에 실패한다 — 어느 버전부터 있는지는 확인하지 못했다.
/// Windows 미검증, CI 로 확인 필요
pub fn prepare_args(spec: &SessionSpec, windows: bool) -> (Vec<String>, Option<PromptFile>) {
    let file = needs_prompt_file(&spec.cli, &spec.system, windows)
        .then(|| PromptFile::write(&spec.system))
        .flatten();
    (
        session_args_with(spec, file.as_ref().map(PromptFile::path)),
        file,
    )
}

/// 세션 CLI 인자 — Agent SDK 가 query() 옵션으로 만들던 것과 같은 값
pub fn session_args(spec: &SessionSpec) -> Vec<String> {
    session_args_with(spec, None)
}

/// `prompt_file` 이 있으면 시스템 프롬프트를 `--append-system-prompt-file` 로 싣는다
pub fn session_args_with(spec: &SessionSpec, prompt_file: Option<&Path>) -> Vec<String> {
    let sources = if spec.user_settings {
        "user,project,local"
    } else {
        "project,local"
    };
    let mut base: Vec<String> = vec![
        "--setting-sources".into(),
        sources.into(),
        "--disallowedTools".into(),
        DISALLOWED.join(","),
        "--permission-mode".into(),
        "default".into(),
        // 권한 모드 '모두 허용' 으로 턴 중에 바꿀 수 있게 — 이 값만으로는 아무것도 허용하지 않는다
        "--allow-dangerously-skip-permissions".into(),
    ];
    if !spec.system.is_empty() {
        match prompt_file {
            Some(file) => base.extend([
                "--append-system-prompt-file".into(),
                file.to_string_lossy().into_owned(),
            ]),
            None => base.extend(["--append-system-prompt".into(), spec.system.clone()]),
        }
    }
    let mut args = claude_mcp_args(&spec.mcp, &base);
    if let Some(model) = &spec.model {
        args.push(format!("--model={model}"));
    }
    if let Some(effort) = &spec.effort {
        args.push(format!("--effort={effort}"));
    }
    if let Some(resume) = &spec.resume {
        args.push(format!("--resume={resume}"));
    }
    args
}

/// 사용자 메시지 본문 — 그림이 없으면 글 그대로
pub fn user_content(prompt: &str, images: &[ChatImage]) -> Value {
    if images.is_empty() {
        return Value::String(prompt.to_string());
    }
    let mut blocks: Vec<Value> = images
        .iter()
        .map(|i| {
            json!({"type": "image", "source": {"type": "base64", "media_type": i.media_type, "data": i.data}})
        })
        .collect();
    blocks.push(json!({"type": "text", "text": prompt}));
    Value::Array(blocks)
}

/// 읽기 전용 턴이 쓸 수 있는 도구 — 읽기 도구·앱 설정에 켠 MCP 서버. 곁일 턴은 웹 도구도 뺀다
#[derive(Debug, Clone)]
struct Readable {
    app_mcp: Vec<String>,
}

impl Readable {
    fn allows(&self, tool: &str, offline: bool) -> bool {
        let read = READ_TOOLS.contains(&tool) || self.app_mcp.iter().any(|p| tool.starts_with(p));
        read && !(offline && WEB_TOOLS.contains(&tool))
    }
}

struct Turn {
    id: u64,
    tx: UnboundedSender<EngineEvent>,
    readonly: bool,
    offline: bool,
    /// 사용자 메시지를 보냈다 — 그 전의 멈춤은 보내지 않고 끝낸다
    sent: bool,
    canceled: bool,
    timed_out: bool,
    timer: Option<JoinHandle<()>>,
    /// 화면의 답을 기다리는 승인 요청
    pending: HashSet<String>,
}

#[derive(Default)]
struct State {
    current: Option<Turn>,
    next_turn: u64,
    mode: String,
    model: Option<String>,
    initialized: bool,
    closed: bool,
}

/// 훅이 보는 지금 턴 — (읽기 전용, 곁일). 턴이 없으면 None
type HookView = Arc<Mutex<Option<(bool, bool)>>>;

struct Inner {
    control: Option<Arc<ClaudeControl>>,
    spawn_error: String,
    state: Mutex<State>,
    hook_view: HookView,
    readable: Readable,
    init: OnceCell<Result<Value, String>>,
    options: ClaudeSessionOptions,
    /// 연 런타임 — 끄기·멈춤은 런타임 밖(앱 종료 처리 등)에서도 불린다
    runtime: Handle,
    /// 세션이 버려질 때 지운다 — 프로세스(`control`)보다 나중에 떨어지도록 맨 끝에 둔다
    _prompt_file: Option<PromptFile>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct ClaudeSession {
    inner: Arc<Inner>,
}

/// 세션을 연다 — claude 를 바로 띄우고 초기화는 첫 턴·첫 `/` 목록에서 한다. tokio 런타임 안에서 불러야 한다
pub fn open_claude_session(
    spec: SessionSpec,
    options: ClaudeSessionOptions,
) -> Arc<dyn ChatSession> {
    let readable = Readable {
        // 읽기 전용 턴의 MCP 는 앱 설정에 켠 서버만 — 사용자 설정(`~/.claude`)의 서버는 쓰기 도구일 수 있다
        app_mcp: spec
            .mcp
            .iter()
            .filter(|s| s.enabled)
            .map(|s| format!("mcp__{}__", s.name))
            .collect(),
    };
    let hook_view: HookView = Arc::default();
    let hook_readable = readable.clone();
    let view = Arc::clone(&hook_view);
    let mut control_options = ClaudeOptions::new(&spec.cli, &spec.vault_dir);
    let (args, prompt_file) = prepare_args(&spec, cfg!(windows));
    control_options.args = args;
    control_options.env = spec.env.clone();
    control_options.permission_timeout = NO_PERMISSION_TIMEOUT;
    control_options.control_timeout = options.control_timeout;
    control_options.pre_tool_use = Some(Arc::new(move |tool: &str| {
        let (readonly, offline) = (*lock(&view))?;
        (readonly && !hook_readable.allows(tool, offline)).then(|| READONLY_DENIED.to_string())
    }));
    let (control, events, spawn_error) = match ClaudeControl::spawn(control_options) {
        Ok((control, events)) => (Some(Arc::new(control)), Some(events), String::new()),
        Err(err) => (None, None, err.to_string()),
    };
    let inner = Arc::new(Inner {
        control,
        spawn_error,
        state: Mutex::new(State {
            mode: "default".into(),
            model: spec.model.clone(),
            ..State::default()
        }),
        hook_view,
        readable,
        init: OnceCell::new(),
        options,
        runtime: Handle::current(),
        _prompt_file: prompt_file,
    });
    if let Some(events) = events {
        tokio::spawn(pump(Arc::downgrade(&inner), events));
    }
    Arc::new(ClaudeSession { inner })
}

/// 프로세스 출력 — 턴 밖에서 온 것은 버린다
async fn pump(inner: Weak<Inner>, mut events: UnboundedReceiver<EngineEvent>) {
    while let Some(event) = events.recv().await {
        let Some(inner) = inner.upgrade() else {
            return;
        };
        inner.on_event(event);
    }
}

impl Inner {
    fn control(&self) -> Option<&Arc<ClaudeControl>> {
        self.control.as_ref()
    }

    fn alive(&self) -> bool {
        !lock(&self.state).closed && self.control().is_some_and(|c| !c.is_closed())
    }

    /// CLI 에 승인 답을 쓴다 — 답할 요청이 이미 없으면(턴이 끝나 CLI 가 거뒀다) 조용히 끝난다
    fn answer(&self, id: String, decision: Decision) {
        let Some(control) = self.control().cloned() else {
            return;
        };
        self.runtime.spawn(async move {
            let _ = control.respond(&id, decision).await;
        });
    }

    fn deny(message: &str) -> Decision {
        Decision::Deny {
            message: message.to_string(),
        }
    }

    fn on_event(self: &Arc<Self>, event: EngineEvent) {
        let mut st = lock(&self.state);
        let initialized = st.initialized;
        let Some(turn) = st.current.as_mut() else {
            if let EngineEvent::Permission { id, .. } = event {
                drop(st);
                self.answer(id, Self::deny(NO_TURN_DENIED));
            }
            return;
        };
        match event {
            EngineEvent::Permission {
                id,
                tool,
                target,
                rule,
            } => {
                // 멈춘 턴에 늦게 온 요청 — 카드를 띄우지 않는다
                if turn.canceled {
                    drop(st);
                    return self.answer(id, Self::deny(STOPPED_DENIED));
                }
                if turn.readonly {
                    // 훅을 지나온 것은 읽기 도구·앱 MCP 뿐이다 — 묻지 않고 쓴다
                    let decision = if self.readable.allows(&tool, turn.offline) {
                        Decision::Allow
                    } else {
                        Self::deny(READONLY_DENIED)
                    };
                    drop(st);
                    return self.answer(id, decision);
                }
                turn.pending.insert(id.clone());
                if let Some(timer) = turn.timer.take() {
                    timer.abort();
                }
                let _ = turn.tx.send(EngineEvent::Permission {
                    id,
                    tool,
                    target,
                    rule,
                });
            }
            EngineEvent::Done { ok, canceled } => {
                let done = if turn.canceled {
                    (false, true)
                } else if turn.timed_out {
                    (false, false)
                } else {
                    (ok, canceled)
                };
                self.end_turn(&mut st, done);
            }
            // 프로세스가 끝나 턴이 닫혔다 — 열기 전이면 시작 실패(구버전 claude), 연 뒤면 멈춤
            EngineEvent::Error { message } if self.control().is_some_and(|c| c.is_closed()) => {
                let reason = if initialized {
                    FailReason::SessionDied
                } else {
                    FailReason::SessionStartFailed
                };
                let _ = turn.tx.send(EngineEvent::Fail {
                    reason,
                    detail: message,
                });
            }
            other => {
                let _ = turn.tx.send(other);
                let turn_id = turn.id;
                self.arm_timer(&mut st, turn_id);
            }
        }
    }

    /// 출력이 끊긴 채 시간이 지나면 멈춘다 — 승인 카드를 보는 동안은 세지 않는다
    fn arm_timer(self: &Arc<Self>, st: &mut State, turn_id: u64) {
        let Some(turn) = st.current.as_mut().filter(|t| t.id == turn_id) else {
            return;
        };
        if let Some(timer) = turn.timer.take() {
            timer.abort();
        }
        if !turn.pending.is_empty() {
            return;
        }
        let me = Arc::downgrade(self);
        let wait = self.options.turn_timeout;
        turn.timer = Some(self.runtime.spawn(async move {
            tokio::time::sleep(wait).await;
            if let Some(me) = me.upgrade() {
                me.on_timeout(turn_id);
            }
        }));
    }

    fn on_timeout(self: &Arc<Self>, turn_id: u64) {
        {
            let mut st = lock(&self.state);
            let Some(turn) = st.current.as_mut().filter(|t| t.id == turn_id) else {
                return;
            };
            turn.timed_out = true;
            turn.timer = None;
            let _ = turn.tx.send(EngineEvent::Fail {
                reason: FailReason::TimedOut,
                detail: String::new(),
            });
        }
        self.interrupt_turn(turn_id, Vec::new());
    }

    /// 턴을 닫는다 — 기다리던 승인은 거절로 답하고 done 하나를 보낸 뒤 채널을 닫는다(바쁨 표시가 먼저 풀린다)
    fn end_turn(&self, st: &mut State, (ok, canceled): (bool, bool)) {
        let Some(mut turn) = st.current.take() else {
            return;
        };
        *lock(&self.hook_view) = None;
        if let Some(timer) = turn.timer.take() {
            timer.abort();
        }
        for id in turn.pending.drain() {
            self.answer(id, Self::deny(USER_DENIED));
        }
        let _ = turn.tx.send(EngineEvent::Done { ok, canceled });
    }

    /// 멈춤 요청 — 시간 안에 턴이 끝나지 않거나 요청이 실패하면 프로세스째 끈다(남은 출력이 다음 턴에 섞이지 않게).
    /// 승인 카드의 거절을 먼저 쓴다 — 늦게 간 거절에 대한 출력이 다음 턴 답으로 섞인다
    fn interrupt_turn(self: &Arc<Self>, turn_id: u64, denials: Vec<String>) {
        let Some(control) = self.control().cloned() else {
            return;
        };
        let me = Arc::clone(self);
        self.runtime.spawn(async move {
            for id in denials {
                let _ = control.respond(&id, Self::deny(USER_DENIED)).await;
            }
            let guard_me = Arc::downgrade(&me);
            let grace = me.options.interrupt_grace;
            let guard = tokio::spawn(async move {
                tokio::time::sleep(grace).await;
                if let Some(me) = guard_me.upgrade() {
                    me.shut(turn_id);
                }
            });
            if control.interrupt().await.is_err() {
                guard.abort();
                me.shut(turn_id);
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
                self.end_turn(&mut st, (false, false));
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
            self.end_turn(&mut st, (false, true));
        }
        if let Some(control) = self.control().cloned() {
            // 옛 판처럼 바로 그룹째 끈다(MCP 손주까지) — 회수는 뒤에서. 앱이 꺼지는 중이라 회수가 못 돌아도 남지 않는다
            kill_tree(control.pid());
            self.runtime.spawn(async move {
                let _ = control.shutdown().await;
            });
        }
    }

    async fn initialize(&self) -> Result<Value, String> {
        let Some(control) = self.control() else {
            return Err(self.spawn_error.clone());
        };
        self.init
            .get_or_init(|| async {
                control
                    .initialize(Some(pre_tool_use_hooks()))
                    .await
                    .map_err(|e| e.to_string())
            })
            .await
            .clone()
    }

    /// 시작 실패 원문 — stderr 끝이 먼저(구버전 claude 의 "unknown option" 등). stderr 를 다 읽을 틈을 잠깐 준다
    async fn start_detail(&self, raw: &str) -> String {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let stderr = self.control().map(|c| c.stderr_tail()).unwrap_or_default();
        let stderr = stderr.trim();
        if stderr.is_empty() {
            raw.to_string()
        } else {
            with_prompt_file_hint(stderr)
        }
    }

    fn fail_turn(&self, turn_id: u64, event: EngineEvent) {
        let mut st = lock(&self.state);
        let Some(turn) = st.current.as_ref().filter(|t| t.id == turn_id) else {
            return;
        };
        let _ = turn.tx.send(event);
        self.end_turn(&mut st, (false, false));
    }

    async fn start(self: Arc<Self>, turn_id: u64, turn: SessionTurn) {
        let Some(control) = self.control().cloned() else {
            return;
        };
        // 처음 여는 프로세스는 초기화(명령 목록 등)를 마쳐야 턴을 받는다 — 구버전 claude 는 여기서 실패한다
        if let Err(raw) = self.initialize().await {
            let detail = self.start_detail(&raw).await;
            return self.fail_turn(
                turn_id,
                EngineEvent::Fail {
                    reason: FailReason::SessionStartFailed,
                    detail,
                },
            );
        }
        let (mode, model) = {
            let mut st = lock(&self.state);
            st.initialized = true;
            (st.mode.clone(), st.model.clone())
        };
        let want = if turn.readonly {
            "default"
        } else {
            turn.mode.claude_mode()
        };
        if want != mode {
            if let Err(e) = control.set_permission_mode(want).await {
                return self.fail_turn(
                    turn_id,
                    EngineEvent::Error {
                        message: format!("set_permission_mode: {e}"),
                    },
                );
            }
            lock(&self.state).mode = want.to_string();
        }
        if let Some(next) = turn
            .model
            .as_deref()
            .filter(|m| Some(*m) != model.as_deref())
        {
            if let Err(e) = control.set_model(Some(next)).await {
                return self.fail_turn(
                    turn_id,
                    EngineEvent::Error {
                        message: format!("set_model: {e}"),
                    },
                );
            }
            lock(&self.state).model = Some(next.to_string());
        }
        {
            let mut st = lock(&self.state);
            let Some(current) = st.current.as_mut().filter(|t| t.id == turn_id) else {
                return;
            };
            if current.canceled {
                return self.end_turn(&mut st, (false, true));
            }
            current.sent = true;
            self.arm_timer(&mut st, turn_id);
        }
        if let Err(e) = control
            .send_user_content(user_content(&turn.prompt, &turn.images))
            .await
        {
            self.fail_turn(
                turn_id,
                EngineEvent::Error {
                    message: format!("send: {e}"),
                },
            );
        }
    }
}

impl ChatSession for ClaudeSession {
    fn alive(&self) -> bool {
        self.inner.alive()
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
        let alive = self.inner.alive();
        let mut st = lock(&self.inner.state);
        if st.current.is_some() {
            refuse(FailReason::SessionBusy, String::new());
            return rx;
        }
        if self.inner.control.is_none() {
            refuse(
                FailReason::SessionStartFailed,
                self.inner.spawn_error.clone(),
            );
            return rx;
        }
        if !alive {
            refuse(FailReason::SessionDied, String::new());
            return rx;
        }
        st.next_turn += 1;
        let turn_id = st.next_turn;
        st.current = Some(Turn {
            id: turn_id,
            tx: tx.clone(),
            readonly: turn.readonly,
            offline: turn.offline,
            sent: false,
            canceled: false,
            timed_out: false,
            timer: None,
            pending: HashSet::new(),
        });
        *lock(&self.inner.hook_view) = Some((turn.readonly, turn.offline));
        drop(st);
        drop(tx);
        self.inner
            .runtime
            .spawn(Arc::clone(&self.inner).start(turn_id, turn));
        rx
    }

    fn interrupt(&self) {
        let (turn_id, denials) = {
            let mut st = lock(&self.inner.state);
            let Some(turn) = st.current.as_mut() else {
                return;
            };
            if turn.canceled {
                return;
            }
            turn.canceled = true;
            if !turn.sent {
                return;
            }
            (turn.id, turn.pending.drain().collect::<Vec<_>>())
        };
        self.inner.interrupt_turn(turn_id, denials);
    }

    fn respond(&self, id: &str, allow: bool) {
        {
            let mut st = lock(&self.inner.state);
            let Some(turn) = st.current.as_mut() else {
                return;
            };
            if !turn.pending.remove(id) {
                return;
            }
            let turn_id = turn.id;
            self.inner.arm_timer(&mut st, turn_id);
        }
        let decision = if allow {
            Decision::Allow
        } else {
            Inner::deny(USER_DENIED)
        };
        self.inner.answer(id.to_string(), decision);
    }

    fn commands(&self) -> BoxFuture<'static, Vec<ChatSkill>> {
        let inner = Arc::clone(&self.inner);
        Box::pin(async move {
            let Ok(init) = inner.initialize().await else {
                return Vec::new();
            };
            lock(&inner.state).initialized = true;
            skills_of(&init)
        })
    }

    fn close(&self) {
        self.inner.close();
    }
}

/// initialize 답의 명령 목록 — 앱이 다루지 못하는 내장 명령은 빼고 사용자 스킬·명령만 이름순
pub fn skills_of(init: &Value) -> Vec<ChatSkill> {
    let mut skills: Vec<ChatSkill> = init
        .get("commands")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|c| c.get("builtin").and_then(Value::as_bool) != Some(true))
        .filter_map(|c| {
            let name = c.get("name").and_then(Value::as_str)?;
            let description = c
                .get("description")
                .and_then(Value::as_str)
                .filter(|d| !d.is_empty())
                .map(str::to_string);
            Some(ChatSkill {
                name: name.to_string(),
                description,
            })
        })
        .collect();
    skills.sort_by(|a, b| a.name.cmp(&b.name));
    skills
}
