//! 켜 둔 채팅 세션 풀 — 대화 id 마다 세션 하나. 쉬는 세션을 포함해 최대 3개, 10분 쉬면 끈다(Electron 판 `chat-sessions.ts`).
//! 넘치면 쉬는 것 중 가장 오래 안 쓴 것부터 끈다 — 도는 세션(턴 중·승인 대기 중)은 끄지 않고, 그 턴이 끝난 뒤 다시 본다.
//! 채팅 서비스에는 턴 하나짜리 [`ChatEngine`] 으로 보인다.
//! ui-hangul-ignore: 개발자 주석

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use doki_engine::EngineEvent;
use doki_engine::mcp::McpServer;
use tokio::sync::mpsc::{self, UnboundedReceiver};
use tokio::task::JoinHandle;

use crate::session::{
    BoxFuture, ChatEngine, ChatSession, ChatSkill, Job, SessionSpec, SessionTurn, session_key,
};

pub const IDLE: Duration = Duration::from_secs(10 * 60);
pub const MAX_OPEN: usize = 3;
/// 아직 대화가 이어받지 않은 세션의 자리 이름 — `/` 목록을 받으며 연 것
const SPARE: &str = "spare:";

pub type OpenSession = Arc<dyn Fn(SessionSpec) -> Arc<dyn ChatSession> + Send + Sync>;

/// 질문마다 같은 것 — 엔진 CLI·모델·MCP·환경. 보관함·system 은 턴(job)에서 온다
#[derive(Debug, Clone)]
pub struct SessionBase {
    pub engine: String,
    pub cli: PathBuf,
    pub mcp: Vec<McpServer>,
    pub user_settings: bool,
    pub model: Option<String>,
    /// 채팅의 생각 깊이(엔진 설정) — 엔진마다 열 때 넣거나 턴마다 넘긴다([`effort_at_open`])
    pub effort: Option<String>,
    pub env: Vec<(String, String)>,
}

/// 채팅 서비스가 부르는 용도 — chat 은 읽기 전용 턴, note 는 노트를 쓸 수 있는 턴, aside 는 압축(웹 도구 없음)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionUse {
    Chat,
    Note,
    Aside,
}

struct Entry {
    key: String,
    vault: PathBuf,
    session: Arc<dyn ChatSession>,
    used_at: u64,
    idle: Option<JoinHandle<()>>,
    /// 꺼내 간 턴 수 — 세션이 바빠지기 전(턴을 넘기기 전)에도 축출·쉬는 타이머가 끄지 않게
    claimed: usize,
}

#[derive(Default)]
struct Inner {
    entries: HashMap<String, Entry>,
    clock: u64,
}

#[derive(Clone)]
pub struct ChatSessions {
    inner: Arc<Mutex<Inner>>,
    open: OpenSession,
    idle: Duration,
    max: usize,
}

fn lock(m: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 끌 세션 — 잠금을 놓은 뒤에 끈다
type Closing = Vec<Arc<dyn ChatSession>>;

fn close_all(closing: Closing) {
    for session in closing {
        session.close();
    }
}

impl ChatSessions {
    pub fn new(open: OpenSession) -> Self {
        Self::with_limits(open, IDLE, MAX_OPEN)
    }

    pub fn with_limits(open: OpenSession, idle: Duration, max: usize) -> Self {
        Self {
            inner: Arc::default(),
            open,
            idle,
            max,
        }
    }

    fn drop_entry(inner: &mut Inner, id: &str, closing: &mut Closing) {
        if let Some(entry) = inner.entries.remove(id) {
            if let Some(timer) = entry.idle {
                timer.abort();
            }
            closing.push(entry.session);
        }
    }

    /// 쉰다 — 마지막 사용 시각을 올리고 쉬는 시간이 지나면 끈다(그때도 돌고 있으면 두고)
    fn rest(&self, inner: &mut Inner, id: &str) {
        inner.clock += 1;
        let clock = inner.clock;
        let Some(entry) = inner.entries.get_mut(id) else {
            return;
        };
        entry.used_at = clock;
        if let Some(timer) = entry.idle.take() {
            timer.abort();
        }
        let pool = Arc::downgrade(&self.inner);
        let session = Arc::clone(&entry.session);
        let id = id.to_string();
        let idle = self.idle;
        entry.idle = Some(tokio::spawn(async move {
            tokio::time::sleep(idle).await;
            let Some(pool) = pool.upgrade() else {
                return;
            };
            let mut closing = Vec::new();
            {
                let mut inner = lock(&pool);
                let same = inner
                    .entries
                    .get(&id)
                    .is_some_and(|e| Arc::ptr_eq(&e.session, &session) && e.claimed == 0);
                if same && !session.busy() {
                    // 제 타이머를 abort 하지 않게 먼저 뗀다
                    if let Some(entry) = inner.entries.get_mut(&id) {
                        entry.idle = None;
                    }
                    Self::drop_entry(&mut inner, &id, &mut closing);
                }
            }
            close_all(closing);
        }));
    }

    /// 넘치면 쉬는 것 중 가장 오래 안 쓴 것부터 끈다 — 도는 세션은 끄지 않는다
    fn evict(&self, inner: &mut Inner, keep: &str, closing: &mut Closing) {
        while inner.entries.len() > self.max {
            let oldest = inner
                .entries
                .iter()
                .filter(|(id, e)| id.as_str() != keep && e.claimed == 0 && !e.session.busy())
                .min_by_key(|(_, e)| e.used_at)
                .map(|(id, _)| id.clone());
            let Some(id) = oldest else {
                return;
            };
            Self::drop_entry(inner, &id, closing);
        }
    }

    fn open_entry(&self, inner: &mut Inner, id: &str, spec: SessionSpec, closing: &mut Closing) {
        inner.clock += 1;
        let entry = Entry {
            key: session_key(&spec),
            vault: spec.vault_dir.clone(),
            session: (self.open)(spec),
            used_at: inner.clock,
            idle: None,
            claimed: 0,
        };
        inner.entries.insert(id.to_string(), entry);
        self.evict(inner, id, closing);
    }

    /// 대화의 세션 — 열 때 정한 것이 바뀌었거나 죽었으면 다시 연다. 새 대화는 미리 연 세션을 이어받는다
    fn session_for(&self, id: &str, spec: SessionSpec) -> Arc<dyn ChatSession> {
        let key = session_key(&spec);
        let mut closing = Vec::new();
        let session = {
            let mut inner = lock(&self.inner);
            let reuse = inner
                .entries
                .get(id)
                .is_some_and(|e| e.key == key && e.session.alive());
            if !reuse {
                Self::drop_entry(&mut inner, id, &mut closing);
                let spare_id = format!("{SPARE}{key}");
                let spare_alive = inner
                    .entries
                    .get(&spare_id)
                    .is_some_and(|e| e.session.alive());
                if spec.resume.is_none() && spare_alive {
                    if let Some(spare) = inner.entries.remove(&spare_id) {
                        inner.entries.insert(id.to_string(), spare);
                    }
                } else {
                    self.open_entry(&mut inner, id, spec, &mut closing);
                }
            }
            let entry = inner.entries.get_mut(id).expect("entry just placed");
            // 도는 동안은 쉬는 타이머를 끄고, 턴이 끝날 때까지 꺼내 간 것으로 센다
            if let Some(timer) = entry.idle.take() {
                timer.abort();
            }
            entry.claimed += 1;
            Arc::clone(&entry.session)
        };
        close_all(closing);
        session
    }

    /// 턴이 끝났다 — 같은 대화의 다른 턴이 아직 돌면 그 턴이 끝날 때 쉰다. 넘쳐 있던 것도 지금 다시 본다
    fn finished(&self, id: &str, session: &Arc<dyn ChatSession>) {
        let mut closing = Vec::new();
        {
            let mut inner = lock(&self.inner);
            let mut same = false;
            if let Some(entry) = inner.entries.get_mut(id)
                && Arc::ptr_eq(&entry.session, session)
            {
                entry.claimed = entry.claimed.saturating_sub(1);
                same = entry.claimed == 0;
            }
            if same && !session.busy() {
                if session.alive() {
                    self.rest(&mut inner, id);
                } else {
                    Self::drop_entry(&mut inner, id, &mut closing);
                }
            }
            self.evict(&mut inner, "", &mut closing);
        }
        close_all(closing);
    }

    /// 대화의 엔진 — 턴마다 세션을 찾거나 연다
    pub fn engine_for(&self, id: &str, base: SessionBase, use_: SessionUse) -> Arc<dyn ChatEngine> {
        Arc::new(PoolEngine {
            pool: self.clone(),
            id: id.to_string(),
            base,
            use_,
            canceled: AtomicBool::new(false),
            session: Mutex::new(None),
        })
    }

    /// `/` 목록 — 그 보관함의 열린 세션에 묻고, 없으면 새 대화가 이어받을 세션을 하나 미리 연다
    pub fn commands(
        &self,
        base: SessionBase,
        vault: &Path,
        system: &str,
    ) -> BoxFuture<'static, Vec<ChatSkill>> {
        let spec = spec_of(&base, vault, system, None);
        let key = session_key(&spec);
        let mut closing = Vec::new();
        let session = {
            let mut inner = lock(&self.inner);
            let open = inner
                .entries
                .values()
                .find(|e| e.key == key && e.session.alive())
                .map(|e| Arc::clone(&e.session));
            match open {
                Some(session) => session,
                None => {
                    // 이 보관함의 미리 연 세션은 하나만 — 아무도 이어받지 못할 것은 치우고 새로 연다
                    let stale: Vec<String> = inner
                        .entries
                        .iter()
                        .filter(|(id, e)| id.starts_with(SPARE) && e.vault == vault)
                        .map(|(id, _)| id.clone())
                        .collect();
                    for id in stale {
                        Self::drop_entry(&mut inner, &id, &mut closing);
                    }
                    let id = format!("{SPARE}{key}");
                    self.open_entry(&mut inner, &id, spec, &mut closing);
                    self.rest(&mut inner, &id);
                    Arc::clone(&inner.entries[&id].session)
                }
            }
        };
        close_all(closing);
        session.commands()
    }

    pub fn close(&self, id: &str) {
        let mut closing = Vec::new();
        Self::drop_entry(&mut lock(&self.inner), id, &mut closing);
        close_all(closing);
    }

    pub fn close_vault(&self, vault: &Path) {
        let mut closing = Vec::new();
        {
            let mut inner = lock(&self.inner);
            let ids: Vec<String> = inner
                .entries
                .iter()
                .filter(|(_, e)| e.vault == vault)
                .map(|(id, _)| id.clone())
                .collect();
            for id in ids {
                Self::drop_entry(&mut inner, &id, &mut closing);
            }
        }
        close_all(closing);
    }

    pub fn close_all(&self) {
        let mut closing = Vec::new();
        {
            let mut inner = lock(&self.inner);
            let ids: Vec<String> = inner.entries.keys().cloned().collect();
            for id in ids {
                Self::drop_entry(&mut inner, &id, &mut closing);
            }
        }
        close_all(closing);
    }

    /// 켜 둔 세션 수
    pub fn size(&self) -> usize {
        lock(&self.inner).entries.len()
    }
}

/// effort 를 열 때 CLI 인자로 받는 엔진 — 바꾸면 다시 열고 앞 대화는 resume 으로 잇는다.
/// pi 는 대화를 남기지 않고(`--no-session`) opencode 는 질문마다 받으므로 턴마다 넘긴다
fn effort_at_open(engine: &str) -> bool {
    matches!(engine, "claude" | "codex")
}

fn spec_of(base: &SessionBase, vault: &Path, system: &str, resume: Option<String>) -> SessionSpec {
    SessionSpec {
        engine: base.engine.clone(),
        cli: base.cli.clone(),
        vault_dir: vault.to_path_buf(),
        system: system.to_string(),
        mcp: base.mcp.clone(),
        user_settings: base.user_settings,
        model: base.model.clone(),
        effort: base.effort.clone().filter(|_| effort_at_open(&base.engine)),
        resume,
        env: base.env.clone(),
    }
}

struct PoolEngine {
    pool: ChatSessions,
    id: String,
    base: SessionBase,
    use_: SessionUse,
    canceled: AtomicBool,
    session: Mutex<Option<Arc<dyn ChatSession>>>,
}

impl PoolEngine {
    fn current(&self) -> Option<Arc<dyn ChatSession>> {
        self.session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl ChatEngine for PoolEngine {
    fn run(&self, job: Job) -> UnboundedReceiver<EngineEvent> {
        let (tx, rx) = mpsc::unbounded_channel();
        if self.canceled.load(Ordering::SeqCst) {
            let _ = tx.send(EngineEvent::Done {
                ok: false,
                canceled: true,
            });
            return rx;
        }
        let spec = spec_of(&self.base, &job.vault_dir, &job.system, job.resume.clone());
        let session = self.pool.session_for(&self.id, spec);
        *self.session.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&session));
        let mut events = session.turn(SessionTurn {
            prompt: job.prompt,
            images: job.images,
            mode: job.mode,
            readonly: self.use_ != SessionUse::Note,
            offline: self.use_ == SessionUse::Aside,
            model: self.base.model.clone(),
            effort: self.base.effort.clone(),
        });
        // 세션을 쥐기 전에 온 멈춤은 그 세션에 닿지 못했다 — 턴을 넘긴 뒤 다시 본다
        if self.canceled.load(Ordering::SeqCst) {
            session.interrupt();
        }
        let pool = self.pool.clone();
        let id = self.id.clone();
        tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                let _ = tx.send(event);
            }
            pool.finished(&id, &session);
        });
        rx
    }

    fn cancel(&self) {
        self.canceled.store(true, Ordering::SeqCst);
        if let Some(session) = self.current() {
            session.interrupt();
        }
    }

    fn respond(&self, id: &str, allow: bool) {
        if let Some(session) = self.current() {
            session.respond(id, allow);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(engine: &str) -> SessionBase {
        SessionBase {
            engine: engine.into(),
            cli: PathBuf::from("cli"),
            mcp: Vec::new(),
            user_settings: true,
            model: None,
            effort: Some("high".into()),
            env: Vec::new(),
        }
    }

    #[test]
    fn effort_opens_claude_and_codex_but_goes_per_turn_for_pi_and_opencode() {
        for engine in ["claude", "codex"] {
            let spec = spec_of(&base(engine), Path::new("/v"), "", None);
            assert_eq!(spec.effort.as_deref(), Some("high"), "{engine}");
        }
        for engine in ["pi", "opencode"] {
            let spec = spec_of(&base(engine), Path::new("/v"), "", None);
            assert_eq!(spec.effort, None, "{engine}");
        }
    }
}
