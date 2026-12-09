//! 켜 두는 채팅 세션 — 대화 하나에 AI 프로그램 하나. 질문마다 띄우지 않고 같은 프로세스에 턴을 보낸다
//! (Electron 판 `chat/session/chat-session.ts`). 엔진별 구현(Claude·Codex)이 [`ChatSession`] 을 채우고 풀이 대화와 묶는다.
//! ui-hangul-ignore: 개발자 주석

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use doki_engine::EngineEvent;
use doki_engine::mcp::McpServer;
use serde::{Deserialize, Serialize};
use specta::Type;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::types::ChatImage;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 입력칸의 권한 모드 — ask = 허용 규칙 밖 도구마다 묻는다 · edits = 파일 고치기는 묻지 않는다 · all = 아무것도 묻지 않는다
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum ChatPermissionMode {
    #[default]
    Ask,
    Edits,
    All,
}

impl ChatPermissionMode {
    /// Claude CLI 권한 모드 이름
    pub fn claude_mode(self) -> &'static str {
        match self {
            Self::Ask => "default",
            Self::Edits => "acceptEdits",
            Self::All => "bypassPermissions",
        }
    }
}

/// 채팅 `/` 목록의 한 줄 — 사용자의 Claude 스킬
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ChatSkill {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// 프로세스를 열 때 정하는 것 — 키 값(`session_key`)이 바뀌면 다시 연다
#[derive(Debug, Clone)]
pub struct SessionSpec {
    /// "claude" · "codex"
    pub engine: String,
    pub cli: PathBuf,
    pub vault_dir: PathBuf,
    pub system: String,
    pub mcp: Vec<McpServer>,
    /// 사용자 PC 의 Claude 설정까지 읽는다 — 끄면 보관함 설정(project,local)만
    pub user_settings: bool,
    /// 처음 모델 — 열린 뒤에는 턴의 model 로 바꾼다
    pub model: Option<String>,
    /// 열 때 정하는 생각 깊이(claude `--effort` · codex `model_reasoning_effort`) — 바뀌면 다시 열고 앞 대화는 resume 으로 잇는다.
    /// pi·opencode 는 None 이고 턴의 effort 로 바꾼다
    pub effort: Option<String>,
    /// 열 때 한 번 이어 붙일 앞 세션
    pub resume: Option<String>,
    /// CLI 환경(키에 넣지 않는다)
    pub env: Vec<(String, String)>,
}

/// 같은 값이면 열린 프로세스를 그대로 쓴다 — 모델·권한 모드는 넣지 않는다(턴마다 바꾼다). 열 때 정하는 effort 는 넣는다
pub fn session_key(spec: &SessionSpec) -> String {
    serde_json::json!([
        spec.engine,
        spec.cli,
        spec.vault_dir,
        spec.system,
        spec.mcp,
        spec.user_settings,
        spec.effort
    ])
    .to_string()
}

/// 턴 하나 — 권한 모드·모델은 열린 프로세스에서 바꾼다
#[derive(Debug, Clone, Default)]
pub struct SessionTurn {
    pub prompt: String,
    pub images: Vec<ChatImage>,
    pub mode: ChatPermissionMode,
    /// 위키화 중·다른 대화가 쓰는 중 — 이 턴만 읽기 도구 밖을 거절한다
    pub readonly: bool,
    /// 웹 도구도 막는다 — 곁일(대화 압축)은 보관함 안에서만 돈다
    pub offline: bool,
    pub model: Option<String>,
    /// 생각 깊이 — pi(`set_thinking_level`)·opencode(`variant`)가 턴마다 쓴다. claude·codex 는 [`SessionSpec::effort`]
    pub effort: Option<String>,
}

pub trait ChatSession: Send + Sync {
    /// 프로세스가 살아 있다 — 죽었으면 풀이 버리고 다시 연다
    fn alive(&self) -> bool;
    /// 턴이 도는 중 — 풀은 도는 세션을 끄지 않는다
    fn busy(&self) -> bool;
    /// 이 턴의 이벤트 — 늘 `done` 하나로 끝나고 채널이 닫힌다. 부르는 즉시 busy 가 된다
    fn turn(&self, turn: SessionTurn) -> UnboundedReceiver<EngineEvent>;
    /// 도는 턴만 멈춘다 — 프로세스와 대화 기억은 남는다
    fn interrupt(&self);
    /// 승인 카드의 답 — 기다리는 요청이 아니면 아무 일도 없다
    fn respond(&self, id: &str, allow: bool);
    /// `/` 목록
    fn commands(&self) -> BoxFuture<'static, Vec<ChatSkill>>;
    /// 끈다 — 도는 턴은 취소로 끝난다(승인을 기다리던 턴도)
    fn close(&self);
}

/// 엔진 하나 — 채팅 서비스에는 턴 하나짜리 엔진으로 보인다(프로세스가 켜져 있는지 모른다)
pub trait ChatEngine: Send + Sync {
    fn run(&self, job: Job) -> UnboundedReceiver<EngineEvent>;
    fn cancel(&self);
    fn respond(&self, id: &str, allow: bool);
}

/// 서비스가 엔진에 넘기는 턴
#[derive(Debug, Clone, Default)]
pub struct Job {
    pub vault_dir: PathBuf,
    pub prompt: String,
    pub system: String,
    pub resume: Option<String>,
    pub mode: ChatPermissionMode,
    pub images: Vec<ChatImage>,
}
