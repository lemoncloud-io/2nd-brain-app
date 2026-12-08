//! stream-json 줄 해석 — Electron 판 `claude-engine.ts` `makeParseMessage` 의 이식. 한 번 도는 실행이 줄마다 부른다.
//! result 줄의 `modelUsage` 를 init 줄이 말한 모델로 맞춰야 해서 해석기는 실행마다 하나씩 쥔다.
//! ui-hangul-ignore: 개발자 주석

use serde_json::{Map, Value};

use crate::{EngineEvent, EngineUsage, FailReason};

/// 실행 결과 줄 — Claude `result`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultLine {
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    pub events: Vec<EngineEvent>,
    pub result: Option<ResultLine>,
}

const FILE_TOOLS: [&str; 4] = ["Write", "Edit", "MultiEdit", "NotebookEdit"];
/// 진행 줄에 보일 대상 — Task(서브에이전트)의 설명·지시, Skill 의 이름도 빈칸으로 두지 않는다
const TARGET_KEYS: [&str; 9] = [
    "file_path",
    "command",
    "pattern",
    "path",
    "url",
    "query",
    "description",
    "prompt",
    "skill",
];
/// 한 요청이 창에 올린 토큰 — 캐시로 읽은 것도 창을 차지한다
const TOKEN_KEYS: [&str; 4] = [
    "input_tokens",
    "cache_creation_input_tokens",
    "cache_read_input_tokens",
    "output_tokens",
];
/// 건너뛴 줄을 알릴 때 보이는 앞부분 길이(옛 판 `line.slice(0, 120)`)
pub(crate) const SKIPPED_PREVIEW: usize = 120;

pub(crate) fn str_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// 도구 입력에서 진행 줄에 보일 대상 하나 — 아는 키가 없으면 빈 글
pub fn oneshot_target(input: Option<&Value>) -> String {
    let Some(input) = input else {
        return String::new();
    };
    TARGET_KEYS
        .iter()
        .find_map(|k| input.get(k).and_then(Value::as_str))
        .unwrap_or_default()
        .to_string()
}

fn sum_tokens(usage: &Map<String, Value>) -> f64 {
    TOKEN_KEYS
        .iter()
        .filter_map(|k| usage.get(*k).and_then(Value::as_f64))
        .sum()
}

/// 창을 얼마나 쓰고 있나 — 마지막 요청 하나의 토큰(턴 합계는 도구를 여러 번 부른 턴에서 같은 캐시를 다시 센다)
fn context_tokens(usage: Option<&Map<String, Value>>) -> f64 {
    let Some(usage) = usage else {
        return 0.0;
    };
    let last = usage
        .get("iterations")
        .and_then(Value::as_array)
        .and_then(|it| it.last())
        .and_then(Value::as_object);
    sum_tokens(last.unwrap_or(usage))
}

/// 이번 턴이 돈 모델의 창 — init 줄의 모델 키가 1차, 없으면 항목이 하나뿐일 때만
fn window_of(
    model_usage: Option<&Map<String, Value>>,
    model: Option<&str>,
) -> (Option<String>, Option<f64>) {
    let empty = Map::new();
    let model_usage = model_usage.unwrap_or(&empty);
    let matched = model.filter(|m| model_usage.contains_key(*m));
    let key = matched.or_else(|| {
        (model_usage.len() == 1)
            .then(|| model_usage.keys().next().map(String::as_str))
            .flatten()
    });
    let Some(key) = key else {
        return (model.map(str::to_string), None);
    };
    let window = model_usage
        .get(key)
        .and_then(|v| v.get("contextWindow"))
        .and_then(Value::as_f64)
        .filter(|w| *w > 0.0);
    (Some(key.to_string()), window)
}

/// result 줄의 사용량 — 창을 모르면 비율 자리는 빈 채로 둔다
fn usage_of(line: &Value, model: Option<&str>) -> EngineUsage {
    let (model, window) = window_of(line.get("modelUsage").and_then(Value::as_object), model);
    let Some(window) = window else {
        return EngineUsage {
            model,
            context_percent: None,
        };
    };
    let percent = (context_tokens(line.get("usage").and_then(Value::as_object)) / window * 100.0)
        .round()
        .clamp(0.0, 100.0);
    EngineUsage {
        model,
        // 0~100 으로 잘랐다
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        context_percent: Some(percent as u32),
    }
}

/// 실행 하나의 줄 해석기
#[derive(Debug, Default)]
pub struct StreamParser {
    running_model: Option<String>,
}

impl StreamParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// JSON 한 줄 — 객체가 아니면 건너뛴 줄로 알리고 실행은 계속된다.
    /// 배열은 옛 판(parseJsonObject 가 typeof 'object' 로 받음)처럼 조용히 지나간다
    pub fn parse_line(&mut self, line: &str) -> Parsed {
        match serde_json::from_str::<Value>(line) {
            Ok(value) if value.is_object() => self.parse_message(&value),
            Ok(Value::Array(_)) => Parsed::default(),
            _ => Parsed {
                events: vec![EngineEvent::Fail {
                    reason: FailReason::LineSkipped,
                    detail: line.chars().take(SKIPPED_PREVIEW).collect(),
                }],
                result: None,
            },
        }
    }

    /// stream-json 메시지 하나 → 이벤트
    pub fn parse_message(&mut self, message: &Value) -> Parsed {
        let kind = message.get("type").and_then(Value::as_str);
        let subtype = message.get("subtype").and_then(Value::as_str);
        match (kind, subtype) {
            (Some("system"), Some("compact_boundary")) => Parsed {
                events: vec![EngineEvent::Compacted],
                result: None,
            },
            (Some("system"), Some("init")) => {
                let Some(id) = message.get("session_id").and_then(Value::as_str) else {
                    return Parsed::default();
                };
                let mut events = vec![EngineEvent::Session { id: id.to_string() }];
                // 모델 이름은 여기서만 온다 — 사용률은 턴이 끝나야 안다
                if let Some(model) = message
                    .get("model")
                    .and_then(Value::as_str)
                    .filter(|m| !m.is_empty())
                {
                    self.running_model = Some(model.to_string());
                    events.push(EngineEvent::Usage {
                        usage: EngineUsage {
                            model: Some(model.to_string()),
                            context_percent: None,
                        },
                    });
                }
                Parsed {
                    events,
                    result: None,
                }
            }
            (Some("result"), _) => self.result(message, subtype),
            (Some("assistant"), _) => Parsed {
                events: assistant_events(message),
                result: None,
            },
            (Some("stream_event"), _) => Parsed {
                events: partial_event(message).into_iter().collect(),
                result: None,
            },
            _ => Parsed::default(),
        }
    }

    fn result(&self, message: &Value, subtype: Option<&str>) -> Parsed {
        let usage = usage_of(message, self.running_model.as_deref());
        // 할 말이 없으면 이벤트를 만들지 않는다 — 빈 사용량은 화면에서 빈 줄이 된다
        let events = if usage.model.is_none() && usage.context_percent.is_none() {
            Vec::new()
        } else {
            vec![EngineEvent::Usage { usage }]
        };
        // 오류 result 의 사유는 `errors` 에 온다(없는 세션 resume 은 result 가 비고 errors 에 사유)
        let errors: Vec<&str> = message
            .get("errors")
            .and_then(Value::as_array)
            .map(|e| {
                e.iter()
                    .filter_map(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let is_error = message.get("is_error").and_then(Value::as_bool) == Some(true);
        let text = if errors.is_empty() {
            message
                .get("result")
                .and_then(Value::as_str)
                .or(subtype)
                .unwrap_or_default()
                .to_string()
        } else {
            errors.join("\n")
        };
        Parsed {
            events,
            result: Some(ResultLine {
                ok: subtype == Some("success") && !is_error,
                message: text,
            }),
        }
    }
}

/// 부분 출력 줄(`--include-partial-messages`) — 글·생각 조각만 알린다. 도구 입력·서명 조각과 블록 경계는 버린다
fn partial_event(message: &Value) -> Option<EngineEvent> {
    let event = message.get("event")?;
    if event.get("type").and_then(Value::as_str) != Some("content_block_delta") {
        return None;
    }
    let delta = event.get("delta")?;
    let piece = |key: &str| {
        delta
            .get(key)
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
    };
    match delta.get("type").and_then(Value::as_str)? {
        "text_delta" => piece("text").map(|text| EngineEvent::TextDelta { text }),
        "thinking_delta" => piece("thinking").map(|text| EngineEvent::ThinkingDelta { text }),
        _ => None,
    }
}

fn assistant_events(message: &Value) -> Vec<EngineEvent> {
    let mut events = Vec::new();
    let items = message
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(Value::as_array);
    for item in items.into_iter().flatten() {
        let text_of = |key: &str| {
            item.get(key)
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty())
        };
        match item.get("type").and_then(Value::as_str) {
            Some("text") => {
                if let Some(text) = text_of("text") {
                    events.push(EngineEvent::Text {
                        text: text.to_string(),
                    });
                }
            }
            // thinking 블록은 문구를 비워 보내는 경우가 있다 — 빈 블록은 알리지 않는다
            Some("thinking") => {
                if let Some(text) = text_of("thinking") {
                    events.push(EngineEvent::Thinking {
                        text: text.to_string(),
                    });
                }
            }
            Some("tool_use") => {
                let Some(name) = text_of("name") else {
                    continue;
                };
                let target = oneshot_target(item.get("input"));
                let file = FILE_TOOLS.contains(&name) && !target.is_empty();
                events.push(EngineEvent::Tool {
                    name: name.to_string(),
                    target: target.clone(),
                });
                if file {
                    events.push(EngineEvent::FileChange { path: target });
                }
            }
            _ => {}
        }
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn partial_text_deltas_become_delta_events_and_other_partials_pass_quietly() {
        let mut p = StreamParser::new();
        let delta = |d: Value| json!({"type": "stream_event", "event": {"type": "content_block_delta", "index": 0, "delta": d}});
        assert_eq!(
            p.parse_message(&delta(json!({"type": "text_delta", "text": "Hel"})))
                .events,
            vec![EngineEvent::TextDelta { text: "Hel".into() }]
        );
        assert_eq!(
            p.parse_message(&delta(json!({"type": "thinking_delta", "thinking": "hmm"})))
                .events,
            vec![EngineEvent::ThinkingDelta { text: "hmm".into() }]
        );
        // 도구 입력·서명 조각, 빈 조각, 조각 아닌 스트림 줄은 이벤트도 결과도 아니다
        for quiet in [
            delta(json!({"type": "input_json_delta", "partial_json": "{"})),
            delta(json!({"type": "signature_delta", "signature": "x"})),
            delta(json!({"type": "text_delta", "text": ""})),
            json!({"type": "stream_event", "event": {"type": "message_start"}}),
            json!({"type": "stream_event", "event": {"type": "content_block_stop", "index": 0}}),
        ] {
            let parsed = p.parse_message(&quiet);
            assert!(
                parsed.events.is_empty() && parsed.result.is_none(),
                "{quiet}"
            );
        }
    }

    #[test]
    fn an_array_line_is_passed_over_quietly_and_a_bare_value_is_skipped() {
        let mut p = StreamParser::new();
        assert_eq!(p.parse_line("[1]").events, vec![]);
        assert_eq!(
            p.parse_line("42").events,
            vec![EngineEvent::Fail {
                reason: FailReason::LineSkipped,
                detail: "42".into()
            }]
        );
    }

    #[test]
    fn task_and_skill_inputs_still_name_a_target() {
        assert_eq!(
            oneshot_target(Some(&json!({"description": "find", "prompt": "p"}))),
            "find"
        );
        assert_eq!(oneshot_target(Some(&json!({"skill": "pdf"}))), "pdf");
        assert_eq!(oneshot_target(Some(&json!({"other": 1}))), "");
    }

    #[test]
    fn several_model_entries_without_a_named_model_give_no_percent() {
        let mut p = StreamParser::new();
        let line = json!({"type": "result", "subtype": "success", "usage": {"input_tokens": 10},
            "modelUsage": {"a": {"contextWindow": 100}, "b": {"contextWindow": 100}}});
        assert_eq!(p.parse_message(&line).events, vec![]);
    }

    #[test]
    fn the_context_share_counts_the_last_iteration_and_stays_within_100() {
        let mut p = StreamParser::new();
        let line = json!({"type": "result", "subtype": "success",
            "usage": {"input_tokens": 999, "iterations": [{"input_tokens": 90}, {"input_tokens": 25}]},
            "modelUsage": {"a": {"contextWindow": 100}}});
        assert_eq!(
            p.parse_message(&line).events,
            vec![EngineEvent::Usage {
                usage: EngineUsage {
                    model: Some("a".into()),
                    context_percent: Some(25)
                }
            }]
        );
        let over = json!({"type": "result", "subtype": "success", "usage": {"input_tokens": 500},
            "modelUsage": {"a": {"contextWindow": 100}}});
        assert_eq!(
            p.parse_message(&over).events,
            vec![EngineEvent::Usage {
                usage: EngineUsage {
                    model: Some("a".into()),
                    context_percent: Some(100)
                }
            }]
        );
    }

    #[test]
    fn a_result_without_errors_uses_its_text_or_subtype() {
        let mut p = StreamParser::new();
        let r = p.parse_message(
            &json!({"type": "result", "subtype": "error_max_turns", "is_error": true}),
        );
        assert_eq!(
            r.result,
            Some(ResultLine {
                ok: false,
                message: "error_max_turns".into()
            })
        );
        let r = p.parse_message(&json!({"type": "result", "subtype": "error", "errors": ["", "no session"], "result": "x"}));
        assert_eq!(r.result.unwrap().message, "no session");
    }
}
