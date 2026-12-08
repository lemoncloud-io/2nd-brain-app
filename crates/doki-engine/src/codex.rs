//! Codex CLI 원샷 — `codex exec --json` 인자와 JSONL 줄 해석(Electron 판 `codex-engine.ts`). 실행 수명은 [`OneShot`].
//! 이벤트 모양은 codex-cli 0.154.0 녹화본 기준: `test/fixtures/fake-codex/recorded/`. ui-hangul-ignore: 개발자 주석

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::mcp::{McpServer, codex_mcp_args};
use crate::oneshot::{DEFAULT_TIMEOUT, LineParser, OneShot, OneShotSpec, Profile};
use crate::stream::{Parsed, ResultLine};
use crate::{EngineEvent, FailReason};

/// 읽지 못한 줄 원문에 붙일 앞부분(글자 수)
const UNREADABLE_PREVIEW: usize = 120;
/// 웹 검색은 켜 둔 채팅 세션만 쓴다 — 기본값에 기대지 않고 설정 키로 끈다(모르는 값은 codex 설정 오류)
const NO_WEB_SEARCH: [&str; 2] = ["-c", "web_search=\"disabled\""];

/// Codex 는 도구 허용 목록 대신 sandbox 모드 — 위키화만 쓰기
fn sandbox(profile: Profile) -> &'static str {
    match profile {
        Profile::Ingest => "workspace-write",
        Profile::Query | Profile::Lint | Profile::Draft => "read-only",
    }
}

/// `codex exec` 인자 — 프롬프트는 stdin(`-`). 인자로 주고 stdin 을 열어 두면 codex 가 입력을 더 기다린다.
/// workspace-write 는 `.git` 을 읽기 전용으로 둔다 — 위키화는 작업 브랜치·커밋이 계약이라 `--add-dir <보관함>/.git` 으로 연다
pub fn codex_args(
    profile: Profile,
    vault: &Path,
    model: Option<&str>,
    mcp: &[McpServer],
) -> Vec<String> {
    let mut args: Vec<String> = ["exec", "--json", "--skip-git-repo-check", "-s"]
        .into_iter()
        .map(String::from)
        .collect();
    args.push(sandbox(profile).into());
    args.push("-C".into());
    args.push(vault.to_string_lossy().into_owned());
    args.extend(NO_WEB_SEARCH.map(String::from));
    if profile == Profile::Ingest {
        args.push("--add-dir".into());
        args.push(vault.join(".git").to_string_lossy().into_owned());
    }
    args.extend(codex_mcp_args(mcp));
    if let Some(model) = model {
        args.extend(["-m".to_string(), model.to_string()]);
    }
    args.push("-".into());
    args
}

/// 오류 문구는 API 응답 JSON 이 문자열로 들어온다 — 안쪽 error.message 가 있으면 그것만. 없으면 빈 문자열(화면은 알 수 없는 오류)
pub fn error_text(raw: Option<&str>) -> String {
    let Some(raw) = raw.filter(|r| !r.is_empty()) else {
        return String::new();
    };
    serde_json::from_str::<Value>(raw)
        .ok()
        .and_then(|v| v.get("error")?.get("message")?.as_str().map(str::to_string))
        .unwrap_or_else(|| raw.to_string())
}

fn str_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn failed(message: String) -> Option<ResultLine> {
    Some(ResultLine { ok: false, message })
}

/// codex JSONL 줄 해석 — 상태가 없다
#[derive(Default)]
pub struct CodexParser;

impl CodexParser {
    pub fn parse_message(value: &Value) -> Parsed {
        let mut events = Vec::new();
        let item = value.get("item");
        let item_type = item.and_then(|i| str_of(i, "type"));
        let item_str = |key: &str| item.and_then(|i| str_of(i, key)).filter(|s| !s.is_empty());
        let result = match str_of(value, "type") {
            Some("thread.started") => {
                if let Some(id) = str_of(value, "thread_id") {
                    events.push(EngineEvent::Session { id: id.into() });
                }
                None
            }
            Some("item.started") => {
                // 명령은 시작 때 한 번만 알린다 — completed 는 같은 명령의 결과다
                if item_type == Some("command_execution")
                    && let Some(command) = item_str("command")
                {
                    events.push(EngineEvent::Tool {
                        name: "command".into(),
                        target: command.into(),
                    });
                }
                // 파일 쓰기(apply_patch) — 녹화: changes[].path 는 절대경로
                if item_type == Some("file_change") {
                    let changes = item
                        .and_then(|i| i.get("changes"))
                        .and_then(Value::as_array);
                    for change in changes.into_iter().flatten() {
                        if let Some(path) = str_of(change, "path").filter(|p| !p.is_empty()) {
                            events.push(EngineEvent::FileChange { path: path.into() });
                        }
                    }
                }
                None
            }
            Some("item.completed") => {
                // item 타입 error 는 경고다(녹화: 모델 메타데이터 없음 → 기본값) — 실패로 치지 않는다
                if item_type == Some("agent_message")
                    && let Some(text) = item_str("text")
                {
                    events.push(EngineEvent::Text { text: text.into() });
                }
                None
            }
            Some("turn.completed") => Some(ResultLine {
                ok: true,
                message: String::new(),
            }),
            Some("turn.failed") => failed(error_text(
                value.get("error").and_then(|e| str_of(e, "message")),
            )),
            // 뒤따르는 turn.failed 가 같은 문구를 싣는다 — 결과만 실패로 두고 이벤트는 내지 않는다
            Some("error") => failed(error_text(str_of(value, "message"))),
            _ => None,
        };
        Parsed { events, result }
    }
}

impl LineParser for CodexParser {
    fn parse_line(&mut self, line: &str) -> Parsed {
        match serde_json::from_str::<Value>(line) {
            Ok(value) if value.is_object() => Self::parse_message(&value),
            // 옛 판 parseJsonObject 는 배열도 객체로 받아 아무 이벤트 없이 지나갔다
            Ok(Value::Array(_)) => Parsed::default(),
            _ => Parsed {
                events: vec![EngineEvent::Fail {
                    reason: FailReason::Unreadable,
                    detail: format!(
                        "codex JSON parse failed: {}",
                        line.chars().take(UNREADABLE_PREVIEW).collect::<String>()
                    ),
                }],
                result: None,
            },
        }
    }
}

fn codex_parser() -> Box<dyn LineParser> {
    Box::new(CodexParser)
}

/// Codex CLI 원샷 — 보관함 lock 은 ingest 프로필만 잡는다
pub fn codex_oneshot(
    cli: PathBuf,
    profile: Profile,
    model: Option<&str>,
    mcp: &[McpServer],
    env: Option<Vec<(String, String)>>,
) -> OneShot {
    let model = model.map(str::to_string);
    let mcp = mcp.to_vec();
    OneShot::new(OneShotSpec {
        name: "codex".into(),
        cli,
        args: Box::new(move |vault| codex_args(profile, vault, model.as_deref(), &mcp)),
        env,
        lock: profile == Profile::Ingest,
        timeout: DEFAULT_TIMEOUT,
        no_result_message: "codex ended without completing the turn".into(),
        parser: codex_parser,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn error_text_takes_the_inner_api_message_or_the_raw_text() {
        let inner = r#"{"type":"error","status":400,"error":{"type":"x","message":"bad model"}}"#;
        assert_eq!(error_text(Some(inner)), "bad model");
        assert_eq!(error_text(Some("plain")), "plain");
        assert_eq!(error_text(Some("null")), "null");
        assert_eq!(error_text(Some("")), "");
        assert_eq!(error_text(None), "");
    }

    #[test]
    fn unreadable_lines_carry_their_start_and_arrays_pass_quietly() {
        let mut p = CodexParser;
        let long = "x".repeat(300);
        assert_eq!(
            p.parse_line(&long).events,
            vec![EngineEvent::Fail {
                reason: FailReason::Unreadable,
                detail: format!("codex JSON parse failed: {}", "x".repeat(120)),
            }]
        );
        assert_eq!(p.parse_line("[1]"), Parsed::default());
    }

    #[test]
    fn an_error_line_fails_the_result_without_an_event_and_warnings_are_not_errors() {
        let error = CodexParser::parse_message(&json!({"type": "error", "message": "boom"}));
        assert!(error.events.is_empty());
        assert_eq!(error.result, failed("boom".into()));
        let warning = CodexParser::parse_message(
            &json!({"type": "item.completed", "item": {"type": "error", "message": "meta"}}),
        );
        assert_eq!(warning, Parsed::default());
        let no_message = CodexParser::parse_message(&json!({"type": "turn.failed"}));
        assert_eq!(no_message.result, failed(String::new()));
        // 빈 명령·빈 글은 이벤트가 아니다
        let empty = CodexParser::parse_message(
            &json!({"type": "item.started", "item": {"type": "command_execution", "command": ""}}),
        );
        assert!(empty.events.is_empty());
        let no_path = CodexParser::parse_message(
            &json!({"type": "item.started", "item": {"type": "file_change", "changes": [{"path": ""}, {"kind": "add"}]}}),
        );
        assert!(no_path.events.is_empty());
    }
}
