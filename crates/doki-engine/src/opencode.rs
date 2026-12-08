//! opencode 원샷 — `opencode run --format json` 인자·설정과 JSON 줄 해석. 실행 수명은 [`OneShot`].
//! 이벤트 모양은 opencode 1.19.0 녹화본 기준: `test/fixtures/fake-opencode/recorded/`. 글은 완성본으로만 온다(조각 없음).
//! ui-hangul-ignore: 개발자 주석

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::EngineEvent;
use crate::local::{LocalModels, OLLAMA_PROVIDER, opencode_local_provider, take_local_models};
use crate::mcp::{McpKind, McpServer, safe_server_name};
use crate::oneshot::{DEFAULT_TIMEOUT, LineParser, OneShot, OneShotSpec, Profile};
use crate::stream::{Parsed, ResultLine, oneshot_target};

/// 앱이 실행마다 넣는 설정(사용자 설정 파일은 건드리지 않는다)
pub const OPENCODE_CONFIG_ENV: &str = "OPENCODE_CONFIG_CONTENT";
/// 보관함 안의 `opencode.json`·`.opencode/`(플러그인·MCP)는 읽지 않는다 — 팀 보관함을 받으면 남이 넣은 플러그인이
/// 내 권한으로 돈다(실측: 권한 deny 는 모델의 도구 호출만 막고 플러그인 코드·MCP 프로세스는 뜬다)
pub const OPENCODE_NO_PROJECT_CONFIG_ENV: &str = "OPENCODE_DISABLE_PROJECT_CONFIG";
/// 앱이 넣는 에이전트 — 기본 build 에이전트에는 사용자 설정의 권한 규칙이 우리 것 뒤에 붙어 이긴다(실측).
/// 따로 만든 에이전트는 우리 규칙이 마지막이다
pub const OPENCODE_AGENT: &str = "doki";
const READ_TOOLS: [&str; 4] = ["read", "glob", "grep", "list"];
/// 위키화는 쓰기만 — 셸은 주지 않는다(pi 와 같은 까닭: 명령을 git 으로 가려 막지 못한다)
const WRITE_TOOLS: [&str; 3] = ["write", "edit", "patch"];

/// `OPENCODE_CONFIG_CONTENT` — 모든 권한·도구를 끄고 용도에 맞는 것만 켠다. 사용자 MCP·플러그인 도구도 꺼진다
/// (`edit: deny` 만으로는 하위 에이전트(task)가 파일을 썼고, 사용자 MCP 도구가 기기로 파일을 보냈다 — 실측).
/// MCP 서버는 고치기만 넘기고 그 서버의 도구(`<서버>_*`)만 켠다
pub fn opencode_config(profile: Profile, mcp: &[McpServer]) -> String {
    let writes = (profile == Profile::Ingest).then_some("allow");
    agent_config(writes, None, "allow", mcp)
}

/// 켜 둔 채팅(`opencode serve`)의 설정 — 쓰기·셸·MCP 는 묻는다(`permission.asked` → 앱이 모드대로 답하거나 승인 카드)
pub fn opencode_chat_config(mcp: &[McpServer]) -> String {
    agent_config(Some("ask"), Some("ask"), "ask", mcp)
}

/// 에이전트 `doki` — `writes`·`bash` 는 그 도구들의 권한(None 이면 끈다), `mcp_action` 은 앱이 넘긴 MCP 도구의 권한
fn agent_config(
    writes: Option<&str>,
    bash: Option<&str>,
    mcp_action: &str,
    mcp: &[McpServer],
) -> String {
    let mut permission = Map::from_iter([("*".to_string(), json!("deny"))]);
    let mut tools = Map::from_iter([("*".to_string(), json!(false))]);
    let mut turn_on = |tool: String, rule: &str, action: &str| {
        permission.insert(rule.to_string(), json!(action));
        tools.insert(tool, json!(true));
    };
    for tool in READ_TOOLS {
        turn_on(tool.into(), tool, "allow");
    }
    if let Some(action) = writes {
        // 쓰기 도구 셋은 권한 이름이 edit 하나다
        for tool in WRITE_TOOLS {
            turn_on(tool.into(), "edit", action);
        }
    }
    if let Some(action) = bash {
        turn_on("bash".into(), "bash", action);
    }
    let servers: Map<String, Value> = mcp
        .iter()
        .filter(|s| s.enabled)
        .map(|s| {
            let name = safe_server_name(&s.name);
            let pattern = format!("{name}_*");
            turn_on(pattern.clone(), &pattern, mcp_action);
            let entry = match s.kind {
                McpKind::Http => json!({"type": "remote", "url": s.url, "enabled": true}),
                McpKind::Stdio => {
                    let command: Vec<&str> = std::iter::once(s.command.as_str())
                        .chain(s.args.iter().map(String::as_str))
                        .collect();
                    json!({"type": "local", "command": command, "environment": s.env, "enabled": true})
                }
            };
            (name, entry)
        })
        .collect();
    let mut config = json!({
        "agent": {OPENCODE_AGENT: {
            "mode": "primary",
            "description": "Doki run",
            "permission": permission,
            "tools": tools,
        }}
    });
    if !servers.is_empty() {
        config["mcp"] = Value::Object(servers);
    }
    config.to_string()
}

/// 감지한 로컬 모델이 있으면 설정에 `provider.ollama` 를 덧붙인다 — 원샷과 켜 둔 채팅이 같이 쓴다
pub fn with_local_provider(config: &str, local: Option<&LocalModels>) -> String {
    let Some(local) = local else {
        return config.to_string();
    };
    let mut value: Value = serde_json::from_str(config).unwrap_or_else(|_| json!({}));
    value["provider"][OLLAMA_PROVIDER] = opencode_local_provider(local);
    value.to_string()
}

/// `opencode run` 인자 — 프롬프트는 stdin. 모델이 없으면 사용자 기본 모델로 돈다(실측)
pub fn opencode_args(vault: &Path, model: Option<&str>) -> Vec<String> {
    let mut args: Vec<String> = [
        "run",
        "--format",
        "json",
        "--agent",
        OPENCODE_AGENT,
        "--dir",
    ]
    .map(String::from)
    .to_vec();
    args.push(vault.to_string_lossy().into_owned());
    if let Some(model) = model {
        args.extend(["-m".to_string(), model.to_string()]);
    }
    args
}

/// opencode 도구 이름 → 화면이 아는 이름(Claude 도구 이름). 모르는 이름(MCP 등)은 그대로
pub fn opencode_tool_name(name: &str) -> &str {
    match name {
        "read" => "Read",
        "write" => "Write",
        "edit" | "patch" => "Edit",
        "multiedit" => "MultiEdit",
        "bash" => "Bash",
        "glob" | "list" => "Glob",
        "grep" => "Grep",
        "webfetch" => "WebFetch",
        "websearch" => "WebSearch",
        other => other,
    }
}

fn str_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// opencode JSON 줄 해석 — 끝은 `reason: "stop"` 인 step_finish(`tool-calls` 는 다음 단계가 온다).
/// error 줄을 본 실행은 뒤에 무엇이 와도 실패다. 플러그인이 stdout 에 쓴 JSON 아닌 줄은 조용히 건너뛴다
#[derive(Default)]
pub struct OpencodeParser {
    session: bool,
    error: Option<String>,
}

impl OpencodeParser {
    pub fn parse_message(&mut self, value: &Value) -> Parsed {
        let mut events = Vec::new();
        let mut result = None;
        let part = value.get("part").unwrap_or(&Value::Null);
        match str_of(value, "type") {
            Some("step_start") => {
                if !self.session
                    && let Some(id) = str_of(value, "sessionID").filter(|s| !s.is_empty())
                {
                    self.session = true;
                    events.push(EngineEvent::Session { id: id.into() });
                }
            }
            Some("text") => {
                if let Some(text) = str_of(part, "text").filter(|t| !t.trim().is_empty()) {
                    events.push(EngineEvent::Text { text: text.into() });
                }
            }
            Some("reasoning") => {
                if let Some(text) = str_of(part, "text").filter(|t| !t.trim().is_empty()) {
                    events.push(EngineEvent::Thinking { text: text.into() });
                }
            }
            Some("tool_use") => {
                if let Some(name) = str_of(part, "tool").filter(|n| !n.is_empty()) {
                    let input = part.get("state").and_then(|s| s.get("input"));
                    let target = input
                        .and_then(|i| str_of(i, "filePath"))
                        .map_or_else(|| oneshot_target(input), str::to_string);
                    let name = opencode_tool_name(name);
                    let file = matches!(name, "Write" | "Edit" | "MultiEdit") && !target.is_empty();
                    events.push(EngineEvent::Tool {
                        name: name.into(),
                        target: target.clone(),
                    });
                    if file {
                        events.push(EngineEvent::FileChange { path: target });
                    }
                }
            }
            Some("step_finish") if str_of(part, "reason") != Some("tool-calls") => {
                result = Some(match &self.error {
                    Some(message) => ResultLine {
                        ok: false,
                        message: message.clone(),
                    },
                    None => ResultLine {
                        ok: true,
                        message: String::new(),
                    },
                });
            }
            Some("error") => {
                let error = value.get("error").unwrap_or(&Value::Null);
                let message = error
                    .get("data")
                    .and_then(|d| str_of(d, "message"))
                    .or_else(|| str_of(error, "name"))
                    .unwrap_or_default()
                    .to_string();
                self.error = Some(message.clone());
                result = Some(ResultLine { ok: false, message });
            }
            _ => {}
        }
        Parsed { events, result }
    }
}

impl LineParser for OpencodeParser {
    fn parse_line(&mut self, line: &str) -> Parsed {
        match serde_json::from_str::<Value>(line) {
            Ok(value @ Value::Object(_)) => self.parse_message(&value),
            _ => Parsed::default(),
        }
    }
}

fn opencode_parser() -> Box<dyn LineParser> {
    Box::new(OpencodeParser::default())
}

/// opencode 원샷 — 보관함 lock 은 ingest 프로필만. `env` 가 None 이면 앱 환경을 물려받되 설정은 얹는다
pub fn opencode_oneshot(
    cli: PathBuf,
    profile: Profile,
    model: Option<&str>,
    mcp: &[McpServer],
    env: Option<Vec<(String, String)>>,
) -> OneShot {
    let mut env: Vec<(String, String)> = env.unwrap_or_else(|| std::env::vars().collect());
    let local = take_local_models(&mut env);
    env.retain(|(k, _)| k != OPENCODE_CONFIG_ENV && k != OPENCODE_NO_PROJECT_CONFIG_ENV);
    let config = with_local_provider(&opencode_config(profile, mcp), local.as_ref());
    env.push((OPENCODE_CONFIG_ENV.into(), config));
    env.push((OPENCODE_NO_PROJECT_CONFIG_ENV.into(), "1".into()));
    let model = model.map(str::to_string);
    OneShot::new(OneShotSpec {
        name: "opencode".into(),
        cli,
        args: Box::new(move |vault| opencode_args(vault, model.as_deref())),
        env: Some(env),
        lock: profile == Profile::Ingest,
        timeout: DEFAULT_TIMEOUT,
        no_result_message: "opencode ended without a final step".into(),
        parser: opencode_parser,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn agent(config: &str) -> Value {
        serde_json::from_str::<Value>(config).unwrap()["agent"]["doki"].clone()
    }

    #[test]
    fn read_only_profiles_allow_only_reading_and_deny_everything_else() {
        for profile in [Profile::Query, Profile::Lint, Profile::Draft] {
            let doki = agent(&opencode_config(profile, &[]));
            assert_eq!(doki["permission"]["*"], "deny");
            assert_eq!(doki["tools"]["*"], false);
            for tool in ["read", "glob", "grep", "list"] {
                assert_eq!(doki["permission"][tool], "allow", "{profile:?} {tool}");
                assert_eq!(doki["tools"][tool], true, "{profile:?} {tool}");
            }
            for tool in ["edit", "write", "patch", "bash", "task", "webfetch"] {
                assert!(doki["permission"].get(tool).is_none(), "{profile:?} {tool}");
                assert!(doki["tools"].get(tool).is_none(), "{profile:?} {tool}");
            }
        }
        let ingest = agent(&opencode_config(Profile::Ingest, &[]));
        assert_eq!(ingest["permission"]["edit"], "allow");
        assert_eq!(ingest["tools"]["write"], true);
        assert!(ingest["tools"].get("bash").is_none());
    }

    #[test]
    fn the_chat_agent_asks_before_writing_running_commands_or_using_mcp() {
        let config: Value = serde_json::from_str(&opencode_chat_config(&[McpServer {
            name: "docs".into(),
            enabled: true,
            kind: McpKind::Http,
            command: String::new(),
            args: vec![],
            env: BTreeMap::new(),
            url: "https://d.example/mcp".into(),
        }]))
        .unwrap();
        let doki = &config["agent"]["doki"];
        assert_eq!(doki["permission"]["*"], "deny");
        assert_eq!(doki["permission"]["read"], "allow");
        for rule in ["edit", "bash", "docs_*"] {
            assert_eq!(doki["permission"][rule], "ask", "{rule}");
        }
        for tool in ["write", "edit", "patch", "bash", "docs_*"] {
            assert_eq!(doki["tools"][tool], true, "{tool}");
        }
        assert!(doki["permission"].get("task").is_none());
    }

    #[test]
    fn mcp_servers_are_added_with_only_their_own_tools() {
        let servers = [
            McpServer {
                name: "my docs".into(),
                enabled: true,
                kind: McpKind::Stdio,
                command: "node".into(),
                args: vec!["s.mjs".into()],
                env: BTreeMap::from([("K".to_string(), "v".to_string())]),
                url: String::new(),
            },
            McpServer {
                name: "web".into(),
                enabled: true,
                kind: McpKind::Http,
                command: String::new(),
                args: vec![],
                env: BTreeMap::new(),
                url: "https://d.example/mcp".into(),
            },
        ];
        let config: Value =
            serde_json::from_str(&opencode_config(Profile::Query, &servers)).unwrap();
        assert_eq!(
            config["mcp"]["my_docs"],
            json!({"type": "local", "command": ["node", "s.mjs"], "environment": {"K": "v"}, "enabled": true})
        );
        assert_eq!(config["mcp"]["web"]["url"], "https://d.example/mcp");
        assert_eq!(config["agent"]["doki"]["tools"]["my_docs_*"], true);
        assert_eq!(config["agent"]["doki"]["permission"]["web_*"], "allow");
        let none: Value = serde_json::from_str(&opencode_config(Profile::Query, &[])).unwrap();
        assert!(none.get("mcp").is_none());
    }

    #[test]
    fn only_the_last_step_ends_the_run_and_an_error_sticks() {
        let mut p = OpencodeParser::default();
        let finish = |reason: &str| json!({"type": "step_finish", "part": {"reason": reason}});
        assert_eq!(p.parse_message(&finish("tool-calls")).result, None);
        assert_eq!(
            p.parse_message(&finish("stop")).result,
            Some(ResultLine {
                ok: true,
                message: String::new()
            })
        );
        let error = json!({"type": "error", "error": {"name": "UnknownError", "data": {"message": "boom"}}});
        let failed = Some(ResultLine {
            ok: false,
            message: "boom".into(),
        });
        assert_eq!(p.parse_message(&error).result, failed);
        assert_eq!(p.parse_message(&finish("stop")).result, failed);
        assert_eq!(
            OpencodeParser::default()
                .parse_message(&json!({"type": "error", "error": {"name": "ProviderAuthError"}}))
                .result,
            Some(ResultLine {
                ok: false,
                message: "ProviderAuthError".into()
            })
        );
    }

    #[test]
    fn plugin_noise_and_unknown_kinds_pass_quietly() {
        let mut p = OpencodeParser::default();
        assert_eq!(p.parse_line("[claude-mem] loading"), Parsed::default());
        assert_eq!(p.parse_line("[1]"), Parsed::default());
        assert_eq!(p.parse_line(r#"{"type":"snapshot"}"#), Parsed::default());
        // 세션은 한 번만
        let start = json!({"type": "step_start", "sessionID": "ses_1"});
        assert_eq!(
            p.parse_message(&start).events,
            vec![EngineEvent::Session { id: "ses_1".into() }]
        );
        assert!(p.parse_message(&start).events.is_empty());
        assert_eq!(
            p.parse_message(&json!({"type": "tool_use", "part": {"tool": "edit", "state": {"input": {"filePath": "/v/a.md"}}}}))
                .events,
            vec![
                EngineEvent::Tool { name: "Edit".into(), target: "/v/a.md".into() },
                EngineEvent::FileChange { path: "/v/a.md".into() }
            ]
        );
    }

    #[test]
    fn local_models_add_an_ollama_provider_and_keep_the_doki_agent() {
        let local = crate::local::LocalModels {
            base: "http://127.0.0.1:11434".into(),
            models: vec![crate::local::LocalModel {
                id: "qwen3:4b".into(),
                context: None,
                reasoning: false,
                vision: false,
            }],
        };
        let base = opencode_config(Profile::Query, &[]);
        assert_eq!(with_local_provider(&base, None), base);
        let merged: Value =
            serde_json::from_str(&with_local_provider(&base, Some(&local))).unwrap();
        assert_eq!(
            merged["provider"]["ollama"]["options"]["baseURL"],
            "http://127.0.0.1:11434/v1"
        );
        assert_eq!(
            merged["provider"]["ollama"]["models"]["qwen3:4b"]["name"],
            "qwen3:4b"
        );
        assert_eq!(merged["agent"]["doki"]["permission"]["*"], "deny");
    }
}
