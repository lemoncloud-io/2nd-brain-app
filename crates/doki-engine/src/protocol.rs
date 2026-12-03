//! Claude CLI stream-json control protocol 의 메시지 모양.
//! 출처: `@anthropic-ai/claude-agent-sdk` 0.3.309 `sdk.mjs`(번들 한 줄짜리라 위치는 "줄:열"). 실 CLI 2.1.332 로 확인(스파이크 C 기록).
//! CLI 가 바뀌면 모양이 바뀔 수 있다 — 통합 테스트는 가짜 CLI(`test/fixtures/fake-claude/control`)로 하고 실 CLI 는 기록용 한 번.
//! ui-hangul-ignore: 개발자 주석

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// CLI 인자 — sdk.mjs 157:116300 `["--output-format","stream-json","--verbose","--input-format","stream-json"]`,
/// canUseTool 을 쓰면 157:117366 `--permission-prompt-tool=stdio`
pub const STREAM_ARGS: &[&str] = &[
    "--output-format",
    "stream-json",
    "--verbose",
    "--input-format",
    "stream-json",
    "--permission-prompt-tool=stdio",
];

/// 앱 → CLI 한 줄
#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Outgoing {
    User {
        message: UserMessage,
        parent_tool_use_id: Option<String>,
        session_id: String,
    },
    ControlRequest {
        request_id: String,
        request: OutgoingRequest,
    },
    ControlResponse {
        response: ControlResponseBody,
    },
}

/// content 는 글 하나(문자열) 또는 블록 배열(그림 + 글) — sdk 의 SDKUserMessage.message.content 그대로
#[derive(Debug, Serialize)]
pub struct UserMessage {
    pub role: &'static str,
    pub content: Value,
}

/// 앱이 CLI 에 거는 control 요청
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "subtype", rename_all = "snake_case")]
pub enum OutgoingRequest {
    /// sdk.mjs 159:7308 `{subtype:"initialize",hooks:this.initHooksPayload,…}` — hooks 는 `{PreToolUse:[{matcher,hookCallbackIds}]}`
    Initialize {
        #[serde(skip_serializing_if = "Option::is_none")]
        hooks: Option<Value>,
    },
    /// sdk.mjs 159:11170 `this.request({subtype:"interrupt"})`
    Interrupt,
    SetModel {
        model: Option<String>,
    },
    /// sdk.mjs `setPermissionMode(e)` → `{subtype:"set_permission_mode",mode:e}` — default·acceptEdits·bypassPermissions·plan
    SetPermissionMode {
        mode: String,
    },
}

/// control 응답 본문 — 양방향 같은 모양.
/// 성공 sdk.mjs 157:138118 `{type:"control_response",response:{subtype:"success",request_id,response:r}}`,
/// 실패 158:84 `{subtype:"error",request_id,error}`
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "subtype", rename_all = "snake_case")]
pub enum ControlResponseBody {
    Success {
        request_id: String,
        #[serde(default)]
        response: Value,
    },
    Error {
        request_id: String,
        error: String,
    },
}

impl ControlResponseBody {
    pub fn request_id(&self) -> &str {
        match self {
            Self::Success { request_id, .. } | Self::Error { request_id, .. } => request_id,
        }
    }
}

/// CLI → 앱 한 줄. 모르는 `type` 은 [`Incoming::Other`] — 새 메시지 종류가 생겨도 줄을 버리지 않고 넘긴다
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Incoming {
    /// request 는 날것으로 받는다 — 모르는 subtype 도 request_id 로 오류를 돌려줘야 CLI 가 안 멈춘다
    ControlRequest {
        request_id: String,
        request: Value,
    },
    ControlResponse {
        response: ControlResponseBody,
    },
    /// sdk.mjs 157:134653 — CLI 가 묻던 요청을 거둔다(사용자가 CLI 쪽에서 취소 등)
    ControlCancelRequest {
        request_id: String,
    },
    System {
        #[serde(default)]
        subtype: Option<String>,
        #[serde(default)]
        session_id: Option<String>,
    },
    Assistant {
        #[serde(default)]
        message: AssistantMessage,
    },
    Result {
        #[serde(default)]
        is_error: bool,
        #[serde(default)]
        result: Option<String>,
        #[serde(default)]
        errors: Vec<Value>,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Default, Deserialize)]
pub struct AssistantMessage {
    #[serde(default)]
    pub content: Vec<Value>,
}

/// CLI 가 앱에 거는 control 요청 중 앱이 답하는 것.
/// sdk.mjs 159:631 `if(e.request.subtype==="can_use_tool")…canUseTool(e.request.tool_name,e.request.input,…)`.
/// 나머지(hook_callback·mcp_message·…)는 SDK 도 등록한 것이 없으면 159:5425 `throw Error("Unsupported control request subtype: "…)` → 오류 응답
#[derive(Debug, Deserialize)]
#[serde(tag = "subtype", rename_all = "snake_case")]
pub enum IncomingRequest {
    CanUseTool {
        tool_name: String,
        #[serde(default)]
        input: Value,
        #[serde(default)]
        tool_use_id: Option<String>,
        /// CLI 가 제안한 허용 규칙(`[{type:"addRules",behavior:"allow",rules:[{toolName,ruleContent}]}]`)
        #[serde(default)]
        permission_suggestions: Option<Value>,
    },
    /// sdk.mjs `hook_callback` — initialize 에 실어 보낸 훅 id 로 앱 훅을 부른다. 답은 훅 결과(`{}` = 그대로 진행)
    HookCallback {
        callback_id: String,
        #[serde(default)]
        input: Value,
    },
}

/// 승인 요청에 실려 온 허용 규칙 중 그 도구의 첫 규칙 내용 — 없거나 꼴이 다르면 None (Electron 판 `suggestedRule`)
pub fn suggested_rule(suggestions: Option<&Value>, tool: &str) -> Option<String> {
    suggestions?
        .as_array()?
        .iter()
        .filter(|s| {
            s.get("type").and_then(Value::as_str) == Some("addRules")
                && s.get("behavior").and_then(Value::as_str) == Some("allow")
        })
        .filter_map(|s| s.get("rules").and_then(Value::as_array))
        .flatten()
        .find(|r| r.get("toolName").and_then(Value::as_str) == Some(tool))
        .and_then(|r| r.get("ruleContent").and_then(Value::as_str))
        .map(str::to_string)
}

/// can_use_tool 의 답 — sdk.mjs 159:2378 `return{...r,toolUseID:e.request.tool_use_id}`.
/// allow 는 `updatedInput` 을 싣는다(입력을 고치지 않으면 받은 입력 그대로), deny 는 `message`·`interrupt`
#[derive(Debug, Serialize)]
#[serde(tag = "behavior", rename_all = "snake_case")]
pub enum PermissionResult {
    Allow {
        #[serde(rename = "updatedInput")]
        updated_input: Value,
        #[serde(rename = "toolUseID", skip_serializing_if = "Option::is_none")]
        tool_use_id: Option<String>,
    },
    Deny {
        message: String,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        interrupt: bool,
        #[serde(rename = "toolUseID", skip_serializing_if = "Option::is_none")]
        tool_use_id: Option<String>,
    },
}

/// 도구 입력에서 사람이 볼 대상(경로·명령·주소) 하나. 아는 키가 없으면(MCP 도구 등) 입력 JSON 앞부분 —
/// 승인 질문에서 무엇을 허용하는지 빈칸으로 보이면 안 된다
pub fn tool_target(input: &Value) -> String {
    known_target(input).unwrap_or_else(|| {
        let json = input.to_string();
        match json.char_indices().nth(TARGET_PREVIEW_CHARS) {
            Some((cut, _)) => format!("{}…", &json[..cut]),
            None => json,
        }
    })
}

const TARGET_PREVIEW_CHARS: usize = 200;

fn known_target(input: &Value) -> Option<String> {
    [
        "file_path",
        "notebook_path",
        "path",
        "command",
        "url",
        "pattern",
        "query",
    ]
    .iter()
    .find_map(|k| input.get(k).and_then(Value::as_str))
    .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn permission_results_match_the_sdk_shape() {
        let allow = PermissionResult::Allow {
            updated_input: json!({"file_path": "a.md"}),
            tool_use_id: Some("t1".into()),
        };
        assert_eq!(
            serde_json::to_value(allow).unwrap(),
            json!({"behavior": "allow", "updatedInput": {"file_path": "a.md"}, "toolUseID": "t1"})
        );
        let deny = PermissionResult::Deny {
            message: "no".into(),
            interrupt: true,
            tool_use_id: None,
        };
        assert_eq!(
            serde_json::to_value(deny).unwrap(),
            json!({"behavior": "deny", "message": "no", "interrupt": true})
        );
    }

    #[test]
    fn unknown_message_types_and_fields_are_tolerated() {
        let other: Incoming = serde_json::from_str(r#"{"type":"keep_alive"}"#).unwrap();
        assert!(matches!(other, Incoming::Other));
        let result: Incoming =
            serde_json::from_str(r#"{"type":"result","subtype":"success","new_field":1}"#).unwrap();
        assert!(matches!(
            result,
            Incoming::Result {
                is_error: false,
                ..
            }
        ));
    }

    #[test]
    fn unknown_tools_show_their_input_instead_of_an_empty_target() {
        assert_eq!(tool_target(&json!({"file_path": "a.md"})), "a.md");
        assert_eq!(tool_target(&json!({"issue": 7})), r#"{"issue":7}"#);
        let long = tool_target(&json!({"text": "가".repeat(500)}));
        assert_eq!(long.chars().count(), TARGET_PREVIEW_CHARS + 1);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn requests_serialize_with_subtype_tags() {
        let line = Outgoing::ControlRequest {
            request_id: "r1".into(),
            request: OutgoingRequest::Interrupt,
        };
        assert_eq!(
            serde_json::to_value(line).unwrap(),
            json!({"type": "control_request", "request_id": "r1", "request": {"subtype": "interrupt"}})
        );
    }
}
