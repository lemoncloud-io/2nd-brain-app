//! pi 원샷 — `pi -p --mode json` 인자와 JSON 줄 해석. 실행 수명은 [`OneShot`].
//! 이벤트 모양은 pi 1.6.1 녹화본 기준: `test/fixtures/fake-pi/recorded/`. 켜 둔 채팅(`--mode rpc`)도 같은 이벤트라 이 파서를 같이 쓴다.
//! ui-hangul-ignore: 개발자 주석

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::local::{LocalModels, OLLAMA_PROVIDER, pi_local_provider, take_local_models};
use crate::mcp::{McpKind, McpServer, safe_server_name};
use crate::oneshot::{DEFAULT_TIMEOUT, LineParser, OneShot, OneShotSpec, Profile, fixed_args};
use crate::stream::{Parsed, ResultLine, SKIPPED_PREVIEW, oneshot_target, str_of};
use crate::{EngineEvent, FailReason};

/// 확장이 읽는 실행 설정(JSON) — 확장은 읽자마자 지워 MCP 자식에게 물려주지 않는다
pub const PI_EXTENSION_ENV: &str = "DOKI_PI_EXTENSION";
/// 앱 데이터 폴더에 쓰는 확장 파일 이름
pub const PI_EXTENSION_FILE: &str = "doki-pi-extension.ts";
/// 승인 요청 제목 — 켜 둔 채팅(`--mode rpc`)에서 확장의 `ctx.ui.confirm` 이 `extension_ui_request` 로 온다
pub const PI_PERMISSION_TITLE: &str = "doki-permission";
/// 실행마다 넘긴 것만 등록한다(pi 설정 파일에 남기지 않는다). MCP 는 `direct` — 기본(codemode)은 모델에게 도구를 알리지 않는다.
/// `approve` 가 있으면 읽기 도구 밖의 도구 호출마다 앱에 묻고, 거절하면 막는다(채팅의 승인 카드)
const PI_EXTENSION_SOURCE: &str = r#"// Doki: registers what the app passes for this run only. Nothing is saved to pi settings.
export default function (pi: any): void {
  const raw = process.env.DOKI_PI_EXTENSION
  delete process.env.DOKI_PI_EXTENSION
  if (!raw) return
  const config = JSON.parse(raw)
  for (const [name, server] of Object.entries(config.mcpServers ?? {})) pi.registerMcpServer(name, server)
  if (config.ollama) pi.registerProvider('ollama', config.ollama)
  if (!config.approve) return
  const free = new Set(config.approve.free ?? [])
  pi.on('tool_call', async (event: any, ctx: any) => {
    if (free.has(event.toolName)) return
    const ok = await ctx.ui.confirm('doki-permission', JSON.stringify({ tool: event.toolName, input: event.input }))
    if (!ok) return { block: true, reason: 'The user did not allow this tool.' }
  })
}
"#;

/// 사용자 PC 의 pi 설정 중 실행을 바꾸는 것(세션 저장·스킬·프롬프트 틀·테마)을 끈다.
/// 확장은 끄지 않는다 — 사용자가 로그인한 provider 가 확장에서 오기도 한다(cursor 등).
/// 보관함 안의 `.pi/`(확장·MCP·설정)는 읽지 않는다(`-na`) — 팀 보관함을 받으면 남이 넣은 확장이 내 권한으로 돈다.
/// 보관함의 AGENTS.md 는 그대로 읽는다(pi docs/security.md: 문맥 파일은 프로젝트 신뢰와 무관)
pub const PI_ISOLATION_ARGS: [&str; 5] = [
    "--no-session",
    "--no-skills",
    "--no-prompt-templates",
    "--no-themes",
    "--no-approve",
];
const PRINT_ARGS: [&str; 3] = ["-p", "--mode", "json"];
/// 읽기 도구 — 승인 없이 쓴다
pub const PI_READ_TOOLS: [&str; 4] = ["read", "grep", "find", "ls"];
/// 위키화는 쓰기만 — 셸은 주지 않는다. pi 는 셸 명령을 git 으로 가려 막지 못해(Claude 는 `Bash(git:*)`) 자료에 심긴
/// 지시가 아무 명령이나 돌릴 수 있다. 지금 위키화를 부르는 곳은 없다(초안은 읽기 전용, 파일은 앱이 쓴다)
const INGEST_TOOLS: &str = "read,write,edit,grep,find,ls";

/// 앱 데이터 폴더에 확장을 쓴다(내용이 같으면 그대로) — 쓴 경로
pub fn write_pi_extension(dir: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let path = dir.join(PI_EXTENSION_FILE);
    if fs::read_to_string(&path).ok().as_deref() != Some(PI_EXTENSION_SOURCE) {
        fs::write(&path, PI_EXTENSION_SOURCE)?;
    }
    Ok(path)
}

/// 도구 이름 `mcp__<서버>__<도구>` 는 글자·숫자·`_` 밖을 `_` 로 바꾼다(pi docs/mcp.md)
pub fn pi_mcp_tool_pattern(name: &str) -> String {
    let server: String = safe_server_name(name)
        .chars()
        .map(|c| if c == '-' { '_' } else { c })
        .collect();
    format!("mcp__{server}__*")
}

/// 확장에 넘길 설정 — MCP 서버와 승인 묻기(`approve`). 둘 다 없으면 None
pub fn pi_extension_config(
    mcp: &[McpServer],
    approve: bool,
    local: Option<&LocalModels>,
) -> Option<String> {
    let servers: Map<String, Value> = mcp
        .iter()
        .filter(|s| s.enabled)
        .map(|s| {
            let entry = match s.kind {
                McpKind::Http => json!({"url": s.url, "exposure": "direct"}),
                McpKind::Stdio => json!({
                    "command": s.command,
                    "args": s.args,
                    "env": s.env,
                    "exposure": "direct",
                }),
            };
            (safe_server_name(&s.name), entry)
        })
        .collect();
    if servers.is_empty() && !approve && local.is_none() {
        return None;
    }
    let mut config = json!({ "mcpServers": servers });
    if let Some(local) = local {
        config[OLLAMA_PROVIDER] = pi_local_provider(local);
    }
    if approve {
        config["approve"] = json!({ "free": PI_READ_TOOLS });
    }
    Some(config.to_string())
}

/// `pi -p --mode json` 인자 — 프롬프트는 stdin. `--tools` 는 MCP 도구를 남기므로 MCP 가 없으면 `--no-mcp`,
/// 있으면 앱이 넘긴 서버의 도구만 허용 목록에 적는다(사용자 PC 의 MCP 도구가 섞이지 않게)
pub fn pi_args(
    profile: Profile,
    model: Option<&str>,
    mcp: &[McpServer],
    extension: Option<&Path>,
) -> Vec<String> {
    let mut args: Vec<String> = PRINT_ARGS
        .iter()
        .chain(&PI_ISOLATION_ARGS)
        .map(|a| (*a).to_string())
        .collect();
    let mut tools = match profile {
        Profile::Ingest => INGEST_TOOLS.to_string(),
        Profile::Query | Profile::Lint | Profile::Draft => PI_READ_TOOLS.join(","),
    };
    let servers: Vec<&McpServer> = mcp.iter().filter(|s| s.enabled).collect();
    if extension.is_some() && !servers.is_empty() {
        for s in &servers {
            tools.push(',');
            tools.push_str(&pi_mcp_tool_pattern(&s.name));
        }
    } else {
        args.push("--no-mcp".into());
    }
    // 확장은 MCP 서버나 로컬 모델을 넘길 때 싣는다
    if let Some(path) = extension {
        args.extend(["-e".to_string(), path.to_string_lossy().into_owned()]);
    }
    args.extend(["--tools".to_string(), tools]);
    if let Some(model) = model {
        args.extend(["--model".to_string(), model.to_string()]);
    }
    args
}

/// pi 도구 이름 → 화면이 아는 이름(Claude 도구 이름 — 기록 줄 문구·읽은 수 셈). 모르는 이름(MCP 등)은 그대로
pub fn pi_tool_name(name: &str) -> &str {
    match name {
        "read" => "Read",
        "write" => "Write",
        "edit" => "Edit",
        "bash" => "Bash",
        "grep" => "Grep",
        "find" | "ls" => "Glob",
        other => other,
    }
}

/// 오류 문구 — provider 응답이 `404: {"message": …}` 꼴로 온다. 안쪽 message 가 있으면 그것만
pub fn pi_error_text(raw: &str) -> String {
    let body = raw
        .split_once(": ")
        .filter(|(status, _)| status.chars().all(|c| c.is_ascii_digit()))
        .map_or(raw, |(_, body)| body);
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| {
            v.get("message")
                .or_else(|| v.get("error")?.get("message"))?
                .as_str()
                .map(str::to_string)
        })
        .unwrap_or_else(|| raw.to_string())
}

/// pi JSON 줄 해석 — API 오류도 exit 0 으로 끝난다(녹화본 api-error). 마지막 답의 `stopReason` 을 기억했다가
/// `agent_end` 에서 결과로 낸다. 다시 시도할 `agent_end`(`willRetry`)는 끝이 아니다
#[derive(Default)]
pub struct PiParser {
    error: Option<String>,
    /// 조각(text_delta·thinking_delta)을 버린다 — 원샷은 위키 초안만 조각을 흘린다(Claude 의 `--include-partial-messages` 와 같은 자리).
    /// 점검·고치기 화면은 이벤트를 다 쌓아 조각마다 다시 그린다
    quiet: bool,
}

impl PiParser {
    pub fn parse_message(&mut self, value: &Value) -> Parsed {
        let mut events = Vec::new();
        let mut result = None;
        match str_of(value, "type") {
            Some("session") => {
                if let Some(id) = str_of(value, "id") {
                    events.push(EngineEvent::Session { id: id.into() });
                }
            }
            Some("message_update") => {
                let update = value.get("assistantMessageEvent");
                let delta = update
                    .and_then(|u| str_of(u, "delta"))
                    .filter(|d| !d.is_empty());
                match (update.and_then(|u| str_of(u, "type")), delta) {
                    (Some("text_delta"), Some(text)) if !self.quiet => {
                        events.push(EngineEvent::TextDelta { text: text.into() })
                    }
                    (Some("thinking_delta"), Some(text)) if !self.quiet => {
                        events.push(EngineEvent::ThinkingDelta { text: text.into() })
                    }
                    _ => {}
                }
            }
            Some("message_end") => {
                let message = value.get("message");
                if message.and_then(|m| str_of(m, "role")) == Some("assistant") {
                    self.end_message(message.unwrap_or(&Value::Null), &mut events);
                }
            }
            Some("tool_execution_start") => {
                if let Some(name) = str_of(value, "toolName").filter(|n| !n.is_empty()) {
                    let target = oneshot_target(value.get("args"));
                    let name = pi_tool_name(name);
                    let file = matches!(name, "Write" | "Edit") && !target.is_empty();
                    events.push(EngineEvent::Tool {
                        name: name.into(),
                        target: target.clone(),
                    });
                    if file {
                        events.push(EngineEvent::FileChange { path: target });
                    }
                }
            }
            Some("agent_end") if value.get("willRetry") != Some(&Value::Bool(true)) => {
                result = Some(match self.error.take() {
                    Some(message) => ResultLine { ok: false, message },
                    None => ResultLine {
                        ok: true,
                        message: String::new(),
                    },
                });
            }
            _ => {}
        }
        Parsed { events, result }
    }

    /// 답 하나가 끝났다 — 글·생각은 블록마다, 실패(error·aborted)는 결과로 미룬다. 다음 답이 성공하면 지운다
    fn end_message(&mut self, message: &Value, events: &mut Vec<EngineEvent>) {
        for item in message
            .get("content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let text = |key: &str| str_of(item, key).filter(|t| !t.trim().is_empty());
            match str_of(item, "type") {
                Some("text") => {
                    if let Some(text) = text("text") {
                        events.push(EngineEvent::Text { text: text.into() });
                    }
                }
                Some("thinking") => {
                    if let Some(text) = text("thinking") {
                        events.push(EngineEvent::Thinking { text: text.into() });
                    }
                }
                _ => {}
            }
        }
        self.error = match str_of(message, "stopReason") {
            Some(reason @ ("error" | "aborted")) => Some(
                str_of(message, "errorMessage")
                    .filter(|m| !m.is_empty())
                    .map_or_else(|| format!("pi stopped: {reason}"), pi_error_text),
            ),
            _ => None,
        };
    }
}

impl LineParser for PiParser {
    fn parse_line(&mut self, line: &str) -> Parsed {
        match serde_json::from_str::<Value>(line) {
            Ok(value @ Value::Object(_)) => self.parse_message(&value),
            _ => Parsed {
                events: vec![EngineEvent::Fail {
                    reason: FailReason::LineSkipped,
                    detail: line.chars().take(SKIPPED_PREVIEW).collect(),
                }],
                result: None,
            },
        }
    }
}

fn pi_parser() -> Box<dyn LineParser> {
    Box::new(PiParser::default())
}

fn pi_parser_quiet() -> Box<dyn LineParser> {
    Box::new(PiParser {
        quiet: true,
        ..PiParser::default()
    })
}

/// pi 원샷 — 보관함 lock 은 ingest 프로필만. MCP 서버는 확장(`extension`)이 있을 때만 넘긴다(고치기만 서버를 준다).
/// `env` 가 None 이면 앱 환경을 물려받되 확장 설정은 얹는다
pub fn pi_oneshot(
    cli: PathBuf,
    profile: Profile,
    model: Option<&str>,
    mcp: &[McpServer],
    env: Option<Vec<(String, String)>>,
    extension: Option<&Path>,
) -> OneShot {
    let mut env: Vec<(String, String)> = env.unwrap_or_else(|| std::env::vars().collect());
    let local = take_local_models(&mut env);
    env.retain(|(k, _)| k != PI_EXTENSION_ENV);
    let config = extension.and_then(|_| pi_extension_config(mcp, false, local.as_ref()));
    // 넘길 것이 없으면 확장도 싣지 않는다
    let extension = extension.filter(|_| config.is_some());
    if let Some(config) = config {
        env.push((PI_EXTENSION_ENV.into(), config));
    }
    let env = Some(env);
    OneShot::new(OneShotSpec {
        name: "pi".into(),
        cli,
        args: fixed_args(pi_args(profile, model, mcp, extension)),
        env,
        lock: profile == Profile::Ingest,
        timeout: DEFAULT_TIMEOUT,
        no_result_message: "pi ended without an agent_end line".into(),
        parser: if profile == Profile::Draft {
            pi_parser
        } else {
            pi_parser_quiet
        },
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn server(name: &str, enabled: bool) -> McpServer {
        McpServer {
            name: name.into(),
            enabled,
            kind: McpKind::Stdio,
            command: "node".into(),
            args: vec!["s.mjs".into()],
            env: BTreeMap::from([("KEY".to_string(), "v".to_string())]),
            url: String::new(),
        }
    }

    fn value_of(args: &[String], flag: &str) -> Option<String> {
        args.iter()
            .position(|a| a == flag)
            .map(|i| args[i + 1].clone())
    }

    #[test]
    fn read_only_profiles_get_no_write_tools_and_no_user_mcp() {
        for profile in [Profile::Query, Profile::Lint, Profile::Draft] {
            let args = pi_args(profile, Some("zai/glm-5.3"), &[], None);
            assert_eq!(
                value_of(&args, "--tools").as_deref(),
                Some("read,grep,find,ls")
            );
            assert!(args.contains(&"--no-mcp".to_string()), "{profile:?}");
            assert!(args.contains(&"--no-approve".to_string()), "{profile:?}");
            assert_eq!(value_of(&args, "--model").as_deref(), Some("zai/glm-5.3"));
            assert!(!args.contains(&"-e".to_string()));
        }
        let ingest = pi_args(Profile::Ingest, None, &[], None);
        assert_eq!(
            value_of(&ingest, "--tools").as_deref(),
            Some("read,write,edit,grep,find,ls")
        );
        assert!(ingest.contains(&"--no-approve".to_string()));
        assert!(!ingest.contains(&"--model".to_string()));
    }

    #[test]
    fn mcp_servers_ride_the_extension_and_only_their_tools_are_allowed() {
        let ext = Path::new("/data/doki-pi-extension.ts");
        let servers = [server("my-docs", true), server("off", false)];
        let args = pi_args(Profile::Query, None, &servers, Some(ext));
        assert_eq!(
            value_of(&args, "--tools").as_deref(),
            Some("read,grep,find,ls,mcp__my_docs__*")
        );
        assert_eq!(
            value_of(&args, "-e").as_deref(),
            Some("/data/doki-pi-extension.ts")
        );
        assert!(!args.contains(&"--no-mcp".to_string()));
        // 확장을 못 쓰면 MCP 없이 돈다
        assert!(pi_args(Profile::Query, None, &servers, None).contains(&"--no-mcp".to_string()));
        let config: Value =
            serde_json::from_str(&pi_extension_config(&servers, false, None).unwrap()).unwrap();
        assert_eq!(
            config,
            json!({"mcpServers": {"my-docs": {"command": "node", "args": ["s.mjs"], "env": {"KEY": "v"}, "exposure": "direct"}}})
        );
        assert_eq!(
            pi_extension_config(&[server("off", false)], false, None),
            None
        );
        // 채팅은 서버가 없어도 승인 묻기를 싣는다
        let chat: Value =
            serde_json::from_str(&pi_extension_config(&[], true, None).unwrap()).unwrap();
        assert_eq!(
            chat["approve"]["free"],
            json!(["read", "grep", "find", "ls"])
        );
        assert_eq!(safe_server_name("a.b c"), "a_b_c");
    }

    #[test]
    fn deltas_text_thinking_and_tools_map_to_engine_events() {
        let mut p = PiParser::default();
        let delta = |kind: &str, d: &str| json!({"type": "message_update", "assistantMessageEvent": {"type": kind, "delta": d}});
        assert_eq!(
            p.parse_message(&delta("text_delta", "Hel")).events,
            vec![EngineEvent::TextDelta { text: "Hel".into() }]
        );
        assert_eq!(
            p.parse_message(&delta("thinking_delta", "hm")).events,
            vec![EngineEvent::ThinkingDelta { text: "hm".into() }]
        );
        assert!(p.parse_message(&delta("text_delta", "")).events.is_empty());
        assert_eq!(
            p.parse_message(&json!({"type": "tool_execution_start", "toolName": "write", "args": {"path": "wiki/a.md"}}))
                .events,
            vec![
                EngineEvent::Tool { name: "Write".into(), target: "wiki/a.md".into() },
                EngineEvent::FileChange { path: "wiki/a.md".into() }
            ]
        );
        assert_eq!(
            p.parse_message(
                &json!({"type": "tool_execution_start", "toolName": "mcp__x__y", "args": {}})
            )
            .events,
            vec![EngineEvent::Tool {
                name: "mcp__x__y".into(),
                target: String::new()
            }]
        );
        // 모르는 종류는 건너뛴다
        assert_eq!(
            p.parse_message(&json!({"type": "queue_update"})),
            Parsed::default()
        );
    }

    #[test]
    fn a_failed_answer_fails_the_result_unless_a_retry_succeeds() {
        let mut p = PiParser::default();
        let failed = json!({"type": "message_end", "message": {"role": "assistant", "content": [],
            "stopReason": "error", "errorMessage": "404: {\"message\":\"model 'x' not found\"}"}});
        let ok = json!({"type": "message_end", "message": {"role": "assistant",
            "content": [{"type": "text", "text": "done"}], "stopReason": "stop"}});
        p.parse_message(&failed);
        assert_eq!(
            p.parse_message(&json!({"type": "agent_end", "willRetry": true}))
                .result,
            None
        );
        assert_eq!(
            p.parse_message(&ok).events,
            vec![EngineEvent::Text {
                text: "done".into()
            }]
        );
        assert_eq!(
            p.parse_message(&json!({"type": "agent_end"})).result,
            Some(ResultLine {
                ok: true,
                message: String::new()
            })
        );
        p.parse_message(&failed);
        assert_eq!(
            p.parse_message(&json!({"type": "agent_end"})).result,
            Some(ResultLine {
                ok: false,
                message: "model 'x' not found".into()
            })
        );
        assert_eq!(pi_error_text("plain words: here"), "plain words: here");
    }

    #[test]
    fn unreadable_lines_carry_their_start() {
        let mut p = PiParser::default();
        assert_eq!(
            p.parse_line("[cursor-provider] noise").events,
            vec![EngineEvent::Fail {
                reason: FailReason::LineSkipped,
                detail: "[cursor-provider] noise".into()
            }]
        );
    }

    #[test]
    fn the_extension_is_written_once_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_pi_extension(dir.path()).unwrap();
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .contains("registerMcpServer")
        );
        assert_eq!(write_pi_extension(dir.path()).unwrap(), path);
    }

    #[test]
    fn local_models_ride_the_extension_even_without_mcp_servers() {
        let local = crate::local::LocalModels {
            base: "http://127.0.0.1:11434".into(),
            models: vec![crate::local::LocalModel {
                id: "qwen3:4b".into(),
                context: None,
                reasoning: false,
                vision: false,
            }],
        };
        let config: Value =
            serde_json::from_str(&pi_extension_config(&[], false, Some(&local)).unwrap()).unwrap();
        assert_eq!(config["ollama"]["baseUrl"], "http://127.0.0.1:11434/v1");
        assert_eq!(config["ollama"]["models"][0]["id"], "qwen3:4b");
        let args = pi_args(
            Profile::Query,
            Some("ollama/qwen3:4b"),
            &[],
            Some(Path::new("/data/doki-pi-extension.ts")),
        );
        assert_eq!(
            value_of(&args, "-e").as_deref(),
            Some("/data/doki-pi-extension.ts")
        );
        assert!(args.contains(&"--no-mcp".to_string()));
        assert_eq!(
            value_of(&args, "--tools").as_deref(),
            Some("read,grep,find,ls")
        );
        assert!(PI_EXTENSION_SOURCE.contains("pi.registerProvider('ollama', config.ollama)"));
    }
}
