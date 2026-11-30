//! 엔진 — AI 프로그램(CLI)을 자식 프로세스로 띄워 진행을 [`EngineEvent`] 로 알린다.
//! 이벤트 모양은 Electron 판 `src/shared/ipc/engine.ts` `EngineEvent` 와 같은 이름·태그를 쓴다(`type` 태그, kebab-case).
//! ui-hangul-ignore: 개발자 주석

pub mod claude;
pub mod protocol;

use std::time::Duration;

use serde::Serialize;

/// 엔진 진행 이벤트 — 스파이크 C 는 한 턴에 필요한 것만. 사용량·생각·압축 등은 s15 에서 붙인다
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum EngineEvent {
    Session {
        id: String,
    },
    Text {
        text: String,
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
    },
    Error {
        message: String,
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
