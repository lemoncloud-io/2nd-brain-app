//! IPC 로 오가는 채팅 모양 — Electron 판 `src/shared/ipc/chat.ts` 와 같은 이름·태그.
//! 앱이 내는 알림·실패는 문장 대신 종류로 내고(`notice`·`fail`), 렌더러 어댑터가 옛 판과 같은 사전 문장으로 바꾼다.
//! ui-hangul-ignore: 개발자 주석

use doki_engine::{EngineUsage, FailReason};
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

/// 대화의 말 하나
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub role: Role,
    pub text: String,
    #[serde(default)]
    pub refs: Vec<String>,
    /// 답에 딸린 생각 블록
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<String>,
    /// 이 답이 보관함에 만들고 고친 파일(노트 쓰기 — s17)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<ChangeSet>,
    /// 질문에 붙인 그림 수 — 그림 자체는 저장하지 않는다
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<u32>,
}

impl ChatMessage {
    pub fn user(text: &str, images: usize) -> Self {
        Self {
            role: Role::User,
            text: text.to_string(),
            refs: Vec::new(),
            thinking: None,
            changes: None,
            images: (images > 0).then(|| u32::try_from(images).unwrap_or(u32::MAX)),
        }
    }

    pub fn assistant() -> Self {
        Self {
            role: Role::Assistant,
            text: String::new(),
            refs: Vec::new(),
            thinking: None,
            changes: None,
            images: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum ChangeKind {
    Created,
    Edited,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum ChangeState {
    Undone,
    Kept,
}

/// 채팅 한 번이 남긴 파일 하나
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChangeFile {
    pub rel: String,
    pub kind: ChangeKind,
    pub tracked: bool,
    pub after_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<ChangeState>,
}

/// 채팅 쓰기 한 번의 결과(변경 카드)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChangeSet {
    pub id: String,
    pub files: Vec<ChangeFile>,
    #[serde(default)]
    pub blocked: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interrupted: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undone: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pruned: Option<bool>,
}

/// 답 앞에 앱이 알리는 것 — 화면은 사전 문장을 ` · ` 로 잇는다
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum ChatNotice {
    /// 이어가던 세션이 사라져 새 세션으로 다시 물었다
    ResumeFailed,
    /// 다시 답하기의 새 답이 비어 앞 답을 남겼다
    KeptPrevious,
    /// 압축이 일어나지 않았다
    CompactFailed,
}

/// 앱이 낸 실패 — 엔진 원문이 없는 것
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum ChatFailReason {
    /// 답을 받지 못했다
    RunFailed,
    /// 압축을 못 했다 — 다시 누르면 된다
    RunFailedRetry,
    /// 답을 저장하지 못했다
    SaveFailed,
}

/// 채팅 스트리밍 이벤트 — Electron 판 `ChatEvent` 와 같은 태그. `engine-fail`·`fail`·`notice` 는 어댑터가 문장으로
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum ChatEvent {
    Text {
        text: String,
    },
    Notice {
        notices: Vec<ChatNotice>,
    },
    Thinking {
        text: String,
    },
    Refs {
        rels: Vec<String>,
    },
    Usage {
        usage: EngineUsage,
    },
    Tool {
        name: String,
        target: String,
    },
    /// 엔진이 이 도구를 써도 되는지 묻는다 — 승인 카드로 답할 때까지 실행이 기다린다
    Permission {
        id: String,
        tool: String,
        target: String,
    },
    Compacted,
    Changes {
        changes: ChangeSet,
    },
    /// 엔진이 실패한 턴의 원문 — 화면은 옛 판처럼 사용자 문장 + 접은 원문(layeredFailure)
    Error {
        message: String,
    },
    /// 세션·실행부가 낸 실패 종류 — 엔진 이벤트와 같은 사전 문장
    EngineFail {
        reason: FailReason,
        detail: String,
    },
    Fail {
        reason: ChatFailReason,
    },
    Done {
        ok: bool,
        canceled: bool,
    },
}

/// 화면의 답을 기다리는 승인 요청 — 승인 카드 하나
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ChatPermissionRequest {
    pub id: String,
    pub tool: String,
    pub target: String,
}

/// 대화 목록 한 줄
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatSummary {
    pub id: String,
    pub title: String,
    /// epoch ms
    pub updated_at: f64,
}

/// 질문에 붙인 그림 — 엔진이 받는 네 형식, base64 본문(`data:` 머리 없이)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatImage {
    pub media_type: String,
    pub data: String,
}

/// 승인 카드의 답 — session 은 이 대화가 끝날 때까지 같은 도구를 다시 묻지 않는다
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum ChatPermissionAnswer {
    Allow,
    Session,
    Deny,
}

/// 명령이 거절한 사유 — 문장은 렌더러 사전(`chatService.*`·`common.noVault`)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ChatFailure {
    NoVault,
    NoConversation,
    Busy,
    NothingToRegenerate,
    FilesRemain,
    NothingToCompact,
    /// 대화 기록을 쓰지 못했다
    SaveFailed,
    /// AI 프로그램을 못 쓴다 — 명령 오류 code 그대로(`cli-not-installed`·`login-needed` …)
    Cli {
        code: String,
        detail: String,
    },
}
