//! 엔진 — AI 프로그램(CLI)을 자식 프로세스로 띄워 진행을 [`EngineEvent`] 로 알린다.
//! 이벤트 모양은 Electron 판 `src/shared/ipc/engine.ts` `EngineEvent` 와 같은 이름·태그를 쓴다(`type` 태그, kebab-case).
//! ui-hangul-ignore: 개발자 주석

pub mod claude;
pub mod codex;
pub mod local;
pub mod mcp;
pub mod mcp_probe;
pub mod oneshot;
pub mod opencode;
pub mod pi;
pub mod process;
pub mod protocol;
pub mod stream;

use std::time::Duration;

use serde::Serialize;
use specta::Type;

/// 엔진이 스스로 알리는 형편 — 어떤 모델로 돌고 대화가 얼마나 찼나. 모르는 값은 꾸며내지 않고 None
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EngineUsage {
    /// 실제로 돈 모델 이름 — 설정에서 고른 별명이 아니라 CLI 가 해석한 값
    pub model: Option<String>,
    /// 이번 턴이 쓴 컨텍스트 비율(0~100). 창 크기를 모르면 None
    pub context_percent: Option<u32>,
}

/// 앱이 알리는 단계(엔진이 아니라 앱이 낸다) — 이름은 렌더러 사전이 만든다
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    /// 팀 것을 먼저 받는다
    Sync,
    /// AI 프로그램 확인
    Engine,
    /// AI 작업 시작
    Write,
    /// 위키 초안 — 진행 수를 싣는다
    Draft,
    /// 초안을 보관함에 정리
    Assemble,
}

/// 위키 초안 진행 — 마친 자료 수/전체·지금까지 나온 페이지 초안 수, 자료마다의 형편(매번 전부 싣는다 — 화면은 마지막 것만 본다)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct PhaseProgress {
    pub done: u32,
    pub total: u32,
    pub pages: u32,
    pub sources: Vec<SourceProgress>,
}

/// 위키 초안 자료 하나 — name 은 자료 파일 이름(목록 키), pages 는 이 자료로 쓴 페이지 초안 제목
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct SourceProgress {
    pub name: String,
    pub title: String,
    pub state: SourceState,
    pub pages: Vec<String>,
}

/// 위키 초안 자료의 형편 — 이름은 렌더러 사전이 만든다
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum SourceState {
    Waiting,
    Writing,
    Done,
    /// AI 가 쓸 것이 없다고 했다
    Empty,
    /// 다시 써도 계약을 못 지켰다
    Failed,
    /// 같은 내용이 이미 있어 AI 를 부르지 않았다
    Skipped,
}

/// 앱(엔진 실행부)이 내는 실패 — 문구는 렌더러 사전이 만든다(Rust 는 화면 말을 갖지 않는다)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum FailReason {
    /// CLI 가 실패했다 — `detail` 은 CLI 원문(화면은 종류를 가려 한 문장 + 접은 원문)
    Engine,
    /// 같은 보관함에서 위키화가 이미 돈다
    IngestRunning,
    /// 끝나지 않아 잘랐다
    TimedOut,
    /// 결과 줄 없이 끝났다 — `detail` 은 영어 원문
    NotFinished,
    /// 읽을 수 없는 줄을 건너뛰었다 — `detail` 은 그 줄 앞부분
    LineSkipped,
    /// codex 가 JSON 이 아닌 줄을 냈다 — `detail` 은 영어 원문과 그 줄 앞부분(화면은 한 문장 + 접은 원문)
    Unreadable,
    /// 켜 둔 채팅 세션의 AI 프로그램이 턴 도중 끝났다 — `detail` 은 stderr 끝·원문
    SessionDied,
    /// 켜 둔 채팅 세션에 도는 턴이 있는데 또 물었다
    SessionBusy,
    /// 채팅 세션을 열지 못했다(구버전·초기화 실패) — `detail` 은 원문
    SessionStartFailed,
    /// Codex 채팅 세션(app-server)을 열지 못했다 — 옛 codex 이거나 시작 요청에 답이 없다. `detail` 은 원문
    CodexUpdateRequired,
}

/// 엔진 진행 이벤트 — Electron 판 `EngineEvent` 와 같은 태그. 실패는 문구 대신 [`FailReason`] 으로 낸다(`fail`)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum EngineEvent {
    Session {
        id: String,
    },
    Usage {
        usage: EngineUsage,
    },
    /// 앞부분이 요약으로 바뀌었다
    Compacted,
    Text {
        text: String,
    },
    Thinking {
        text: String,
    },
    /// 쓰는 중인 답의 조각(부분 출력을 켠 실행만) — 같은 내용이 블록 끝에 `Text` 로 한 번 더 온다
    TextDelta {
        text: String,
    },
    /// 생각의 조각 — 블록 끝에 `Thinking` 으로 한 번 더 온다
    ThinkingDelta {
        text: String,
    },
    /// 엔진이 파일을 쓰거나 고쳤다
    FileChange {
        path: String,
    },
    Tool {
        name: String,
        target: String,
    },
    /// 엔진이 도구를 써도 되는지 묻는다 — `ClaudeControl::respond(id, …)` 로 답할 때까지 CLI 가 기다린다
    Permission {
        id: String,
        tool: String,
        target: String,
        /// CLI 가 제안한 허용 규칙(셸이면 `git status *` 꼴) — "이 대화에서 계속 허용" 이 명령 단위로 기억한다
        rule: Option<String>,
    },
    Error {
        message: String,
    },
    Fail {
        reason: FailReason,
        detail: String,
    },
    /// 앱이 알리는 단계 전환 — 초안 단계는 진행 수를 싣는다
    Phase {
        phase: Phase,
        progress: Option<PhaseProgress>,
    },
    Done {
        ok: bool,
        canceled: bool,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("could not start the AI program: {0}")]
    Spawn(std::io::Error),
    #[error("could not talk to the AI program: {0}")]
    Io(std::io::Error),
    #[error("the AI program is no longer running")]
    Closed,
    #[error("the AI program did not answer the {0} request within {1:?}")]
    Timeout(String, Duration),
    #[error("the AI program refused the request: {0}")]
    Control(String),
    #[error("no pending permission request with id {0}")]
    UnknownRequest(String),
    #[error("could not encode a message: {0}")]
    Encode(#[from] serde_json::Error),
}
