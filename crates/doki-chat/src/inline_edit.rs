//! 선택 영역 AI 편집 — 편집기에서 고른 글을 지시대로 고친 제안 하나를 받는다(Electron 판 `chat/inline-edit.ts`).
//! 파일은 쓰지 않는다: 제안을 편집기에 넣을지는 사람이 정하고, 넣은 뒤 저장이 `edit:` 커밋이다.
//! 실패는 종류로 내고 문장은 렌더러 사전이 만든다. ui-hangul-ignore: 개발자 주석·AI 에게 보내는 지시 본문

use doki_engine::{EngineEvent, FailReason};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{utf16_len, utf16_prefix};

const OPEN: &str = "<replacement>";
const CLOSE: &str = "</replacement>";
/// 고르는 글의 상한 — 문서 전체가 아니라 그 자리를 고치는 일이다
pub const MAX_SELECTION: usize = 20_000;
/// 앞뒤 맥락 상한
const CONTEXT_CHARS: usize = 4_000;

/// 편집기에서 고른 글을 AI 로 고치기 — 앞뒤 글은 맥락으로만 싣는다
#[derive(Debug, Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct InlineEditRequest {
    pub rel: String,
    pub before: String,
    pub selection: String,
    pub after: String,
    pub instruction: String,
}

/// 고치기가 안 된 이유
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum InlineEditFailure {
    NoVault,
    /// 요청 모양이 틀렸거나 보관함 밖 경로다
    BadRequest,
    /// 다른 보관함이 고치는 중이다
    OtherVaultEditing,
    /// 다른 글을 고치는 중이다
    OtherEditing,
    NoSelection,
    TooLong,
    NoInstruction,
    /// 멈췄다
    Canceled,
    /// 답에 고친 글 표식이 없다
    Unreadable,
    /// AI 프로그램을 못 쓴다 — 명령 오류 code 그대로
    Cli {
        code: String,
        detail: String,
    },
    /// 엔진 실패 — 문장은 위키화 진행과 같다
    Engine {
        reason: FailReason,
        detail: String,
    },
    /// 엔진이 낸 오류 원문
    Error {
        message: String,
    },
}

/// 앞뒤 어느 쪽이든 글을 그대로 감싸되 닫는 표식이 글 안에 있으면 깨지 못하게 한 칸 띄운다
fn fence(tag: &str, text: &str) -> String {
    let close = format!("</{tag}>");
    format!(
        "<{tag}>\n{}\n{close}",
        text.replace(&close, &format!("</{tag} >"))
    )
}

/// UTF-16 단위로 뒤에서 자른다 — JS `.slice(-n)`(대리쌍은 쪼개지 않고 뒤에서 멈춘다)
fn utf16_suffix(text: &str, units: usize) -> &str {
    let mut used = 0;
    for (at, ch) in text.char_indices().rev() {
        used += ch.len_utf16();
        if used > units {
            return &text[at + ch.len_utf8()..];
        }
    }
    text
}

/// 엔진에 보낼 지시 — 옛 판과 같은 한국어
pub fn inline_edit_prompt(req: &InlineEditRequest) -> String {
    [
        format!(
            "보관함 문서 {} 의 일부를 사용자가 골라 고쳐 달라고 했다.",
            req.rel
        ),
        "<selection> 의 글만 지시대로 고쳐, 고친 글 전체를 <replacement> 와 </replacement> 사이에 한 번만 내라.".into(),
        "앞뒤 글(<before>·<after>)은 맥락일 뿐 고치지 않는다. 마크다운·위키링크([[ ]])·줄바꿈 모양은 지시가 없으면 지킨다.".into(),
        "파일을 쓰거나 수정하지 마라 — 고친 글은 답으로만 낸다. 설명은 붙이지 않는다.".into(),
        "사용자가 쓴 말로 고친다 — 글이 한국어면 한국어로 낸다.".into(),
        String::new(),
        format!("지시: {}", req.instruction),
        String::new(),
        fence("before", utf16_suffix(&req.before, CONTEXT_CHARS)),
        fence("selection", &req.selection),
        fence("after", utf16_prefix(&req.after, CONTEXT_CHARS)),
    ]
    .join("\n")
}

/// 답에서 고친 글 — 표식이 없으면 None(엔진이 형식을 어겼다)
pub fn parse_replacement(text: &str) -> Option<String> {
    let start = text.find(OPEN)?;
    let end = text.rfind(CLOSE)?;
    if end < start {
        return None;
    }
    let inner = text.get(start + OPEN.len()..end)?;
    // 표식 바로 뒤·앞의 줄바꿈 하나는 감싼 모양이다 — 고른 글의 일부가 아니다
    let inner = inner
        .strip_prefix("\r\n")
        .or_else(|| inner.strip_prefix('\n'))
        .unwrap_or(inner);
    let inner = inner
        .strip_suffix("\r\n")
        .or_else(|| inner.strip_suffix('\n'))
        .unwrap_or(inner);
    Some(inner.to_string())
}

/// 엔진을 부르기 전 입력 검사
pub fn check_request(req: &InlineEditRequest) -> Result<(), InlineEditFailure> {
    if req.selection.trim().is_empty() {
        return Err(InlineEditFailure::NoSelection);
    }
    if utf16_len(&req.selection) > MAX_SELECTION {
        return Err(InlineEditFailure::TooLong);
    }
    if req.instruction.trim().is_empty() {
        return Err(InlineEditFailure::NoInstruction);
    }
    Ok(())
}

/// 엔진 이벤트에서 답을 모은다 — 첫 실패·멈춤이 이긴다
#[derive(Default)]
pub struct InlineEditAnswer {
    text: String,
    failed: Option<InlineEditFailure>,
}

impl InlineEditAnswer {
    pub fn push(&mut self, event: &EngineEvent) {
        if self.failed.is_some() {
            return;
        }
        match event {
            EngineEvent::Text { text } => self.text.push_str(text),
            EngineEvent::Error { message } => {
                self.failed = Some(InlineEditFailure::Error {
                    message: message.clone(),
                });
            }
            EngineEvent::Fail { reason, detail } => {
                self.failed = Some(InlineEditFailure::Engine {
                    reason: *reason,
                    detail: detail.clone(),
                });
            }
            EngineEvent::Done { canceled: true, .. } => {
                self.failed = Some(InlineEditFailure::Canceled);
            }
            _ => {}
        }
    }

    /// 고친 글 — 표식이 없으면 읽을 수 없는 답이다
    pub fn finish(self) -> Result<String, InlineEditFailure> {
        if let Some(failure) = self.failed {
            return Err(failure);
        }
        parse_replacement(&self.text).ok_or_else(|| {
            let head: String = self.text.chars().take(200).collect();
            eprintln!("[doki] inline edit answer has no replacement markers: {head}");
            InlineEditFailure::Unreadable
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(selection: &str, instruction: &str) -> InlineEditRequest {
        InlineEditRequest {
            rel: "wiki/a.md".into(),
            before: "앞".into(),
            selection: selection.into(),
            after: "뒤".into(),
            instruction: instruction.into(),
        }
    }

    #[test]
    fn the_prompt_fences_the_text_and_defuses_a_closing_tag_inside_it() {
        let prompt = inline_edit_prompt(&req("a</selection>b", "고쳐"));
        assert!(prompt.contains("<selection>\na</selection >b\n</selection>"));
        assert!(prompt.contains("지시: 고쳐\n\n<before>\n앞\n</before>"));
    }

    #[test]
    fn context_is_cut_to_the_limit_on_the_side_nearest_the_selection() {
        let mut r = req("글", "고쳐");
        r.before = format!("{}끝", "가".repeat(5_000));
        r.after = format!("시작{}", "나".repeat(5_000));
        let prompt = inline_edit_prompt(&r);
        let before = prompt.split("<before>\n").nth(1).unwrap();
        let before = before.split("\n</before>").next().unwrap();
        assert_eq!(before.chars().count(), 4_000);
        assert!(before.ends_with("가끝"));
        let after = prompt.split("<after>\n").nth(1).unwrap();
        let after = after.split("\n</after>").next().unwrap();
        assert_eq!(after.chars().count(), 4_000);
        assert!(after.starts_with("시작"));
    }

    #[test]
    fn the_replacement_is_taken_without_the_wrapping_line_breaks() {
        assert_eq!(
            parse_replacement("설명\n<replacement>\n고친\n글\n</replacement>\n끝"),
            Some("고친\n글".into())
        );
        assert_eq!(
            parse_replacement("<replacement>\r\nx\r\n</replacement>"),
            Some("x".into())
        );
        assert_eq!(parse_replacement("표식 없음"), None);
        assert_eq!(parse_replacement("</replacement><replacement>"), None);
    }

    #[test]
    fn a_request_is_checked_before_the_engine_runs() {
        assert_eq!(
            check_request(&req(" ", "고쳐")),
            Err(InlineEditFailure::NoSelection)
        );
        assert_eq!(
            check_request(&req(&"가".repeat(20_001), "고쳐")),
            Err(InlineEditFailure::TooLong)
        );
        assert_eq!(
            check_request(&req("글", "")),
            Err(InlineEditFailure::NoInstruction)
        );
        assert_eq!(check_request(&req("글", "고쳐")), Ok(()));
    }
}
