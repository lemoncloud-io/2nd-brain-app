//! 대화의 마지막 턴 — 다시 답하기가 무엇을 지우고 무엇을 다시 묻는지(Electron 판 `shared/chat-turn.ts`).
//! ui-hangul-ignore: 저장 값(멈춤 표식) — 화면은 사전 문장으로 바꿔 보인다

use crate::types::{ChangeState, ChatMessage, Role};

/// 글 없이 멈춘 답에 저장하는 표식(옛 기록과 같은 값)
pub const STOPPED_MARK: &str = "(멈춤)";

/// answer 가 None 이면 답이 오지 않은 질문이다(실패)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastTurn {
    pub question: String,
    pub answer: Option<ChatMessage>,
}

/// 질문 하나와 그 답으로 끝나는 대화의 마지막 턴. 답 앞에 질문이 없으면 None
pub fn last_turn(messages: &[ChatMessage]) -> Option<LastTurn> {
    let last = messages.last()?;
    if last.role == Role::User {
        return Some(LastTurn {
            question: last.text.clone(),
            answer: None,
        });
    }
    let before = messages.len().checked_sub(2).map(|i| &messages[i])?;
    (before.role == Role::User).then(|| LastTurn {
        question: before.text.clone(),
        answer: Some(last.clone()),
    })
}

/// 이 답이 보관함에 만들거나 고친 파일이 아직 남아 있나
pub fn keeps_files(answer: Option<&ChatMessage>) -> bool {
    let Some(changes) = answer.and_then(|a| a.changes.as_ref()) else {
        return false;
    };
    if changes.undone == Some(true) {
        return false;
    }
    changes
        .files
        .iter()
        .any(|f| f.state != Some(ChangeState::Undone))
}

/// 다시 답하기의 새 답을 남길까 — 끝까지 온 글 있는 답, 또는 파일을 남긴 답
pub fn keeps_new_answer(answer: &ChatMessage, done: Option<(bool, bool)>) -> bool {
    keeps_files(Some(answer))
        || (done.is_some_and(|(ok, canceled)| ok && !canceled) && !answer.text.is_empty())
}
