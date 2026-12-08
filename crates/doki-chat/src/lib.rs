//! 채팅 — 대화마다 AI 프로그램을 켜 두고(세션 풀) 질문을 다음 턴으로 보낸다. 대화는 보관함별로 저장한다.
//! Electron 판 `src/main/chat/` 의 이식: 풀(`chat-sessions`)·Claude 세션(`claude-session`)·대화 저장(`chat-store`)·
//! 서비스(`chat-service`)·프롬프트·붙인 문서·그림·인용 칩·"이 대화에서 계속 허용". 실패는 종류로 내고 문장은 렌더러 사전이 만든다.
//! ui-hangul-ignore: 개발자 주석

pub mod allow;
pub mod attach;
pub mod cited;
pub mod claude;
pub mod codex;
pub mod images;
pub mod inline_edit;
pub mod opencode;
pub mod pi;
pub mod pool;
pub mod prompts;
pub mod service;
pub mod session;
pub mod store;
pub mod turn;
pub mod types;

pub use pool::{ChatSessions, SessionBase, SessionUse};
pub use service::{Answered, AskInput, ChatService, EngineMaker};
pub use session::{
    ChatEngine, ChatPermissionMode, ChatSession, ChatSkill, Job, SessionSpec, SessionTurn,
};
pub use store::ChatStore;
pub use types::*;

/// JS `.length`·`.slice(0, n)` 와 같은 자 — UTF-16 단위로 앞에서 자른다(대리쌍은 쪼개지 않고 앞에서 멈춘다)
pub(crate) fn utf16_prefix(text: &str, units: usize) -> &str {
    let mut used = 0;
    for (at, ch) in text.char_indices() {
        let next = used + ch.len_utf16();
        if next > units {
            return &text[..at];
        }
        used = next;
    }
    text
}

pub(crate) fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// 지금 시각(epoch ms) — 대화 목록 정렬
pub(crate) fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_millis() as f64)
}
