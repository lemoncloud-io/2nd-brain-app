//! MCP 서버 설정 — 켠 서버만 엔진 CLI 인자로 넘긴다(Electron 판 `shared/mcp-servers.ts`·`engine/mcp-args.ts`).
//! 이름은 CLI 가 도구 이름(`mcp__<이름>__<도구>`)으로 쓰므로 글자·숫자·`-`·`_` 만 받는다.
//! ui-hangul-ignore: 개발자 주석

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};
use specta::Type;

pub const MAX_MCP_SERVERS: usize = 20;
static MCP_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]{1,40}$").expect("mcp name pattern"));
static ENV_KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_]*$").expect("env key pattern"));
static HTTP_URL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^https?://\S+$").expect("url pattern"));

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum McpKind {
    /// 이 컴퓨터에서 명령을 띄운다
    Stdio,
    /// 주소로 붙는다
    Http,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct McpServer {
    pub name: String,
    pub enabled: bool,
    pub kind: McpKind,
    pub command: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub url: String,
}

fn trimmed(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// 하나를 검사한다 — 쓸 수 없는 항목이면 None(이유 문구는 설정 화면 쪽 몫)
pub fn check_mcp_server(raw: &Value) -> Option<McpServer> {
    if !raw.is_object() {
        return None;
    }
    let name = trimmed(raw, "name");
    if !MCP_NAME.is_match(&name) {
        return None;
    }
    let kind = if raw.get("kind").and_then(Value::as_str) == Some("http") {
        McpKind::Http
    } else {
        McpKind::Stdio
    };
    let command = trimmed(raw, "command");
    let url = trimmed(raw, "url");
    match kind {
        McpKind::Stdio if command.is_empty() => return None,
        McpKind::Http if !HTTP_URL.is_match(&url) => return None,
        _ => {}
    }
    let stdio = kind == McpKind::Stdio;
    let args = raw
        .get("args")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let env = raw
        .get("env")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter(|(k, _)| ENV_KEY.is_match(k))
                .filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string())))
                .collect()
        })
        .unwrap_or_default();
    Some(McpServer {
        name,
        enabled: raw.get("enabled") != Some(&Value::Bool(false)),
        kind,
        command: if stdio { command } else { String::new() },
        args: if stdio { args } else { Vec::new() },
        env: if stdio { env } else { BTreeMap::new() },
        url: if stdio { String::new() } else { url },
    })
}

/// 저장·읽기 때 쓴다 — 못 쓰는 항목과 겹치는 이름은 버린다
pub fn normalize_mcp_servers(raw: Option<&Value>) -> Vec<McpServer> {
    let mut out: Vec<McpServer> = Vec::new();
    for item in raw.and_then(Value::as_array).into_iter().flatten() {
        let Some(server) = check_mcp_server(item) else {
            continue;
        };
        if out.iter().any(|s| s.name == server.name) {
            continue;
        }
        out.push(server);
        if out.len() >= MAX_MCP_SERVERS {
            break;
        }
    }
    out
}

/// 서버 이름을 글자·숫자·`_`·`-` 로 — pi·opencode 는 이 이름으로 도구 이름(`mcp__<서버>__*`·`<서버>_*`)을 만든다
pub fn safe_server_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// claude — `--mcp-config <JSON>` 로 서버를 싣고, 비대화 실행은 허용 규칙 밖 도구를 거절하므로
/// `--allowedTools` 에 `mcp__<이름>__*` 를 더한다
pub fn claude_mcp_args(servers: &[McpServer], profile_args: &[String]) -> Vec<String> {
    let on: Vec<&McpServer> = servers.iter().filter(|s| s.enabled).collect();
    let mut args = profile_args.to_vec();
    if on.is_empty() {
        return args;
    }
    let config: serde_json::Map<String, Value> = on
        .iter()
        .map(|s| {
            let entry = match s.kind {
                McpKind::Http => json!({"type": "http", "url": s.url}),
                McpKind::Stdio => {
                    json!({"type": "stdio", "command": s.command, "args": s.args, "env": s.env})
                }
            };
            (s.name.clone(), entry)
        })
        .collect();
    let rules = on
        .iter()
        .map(|s| format!("mcp__{}__*", s.name))
        .collect::<Vec<_>>()
        .join(",");
    match args.iter().position(|a| a == "--allowedTools") {
        Some(at) if at + 1 < args.len() => args[at + 1] = format!("{},{rules}", args[at + 1]),
        _ => args.extend(["--allowedTools".to_string(), rules]),
    }
    args.push("--mcp-config".into());
    args.push(json!({ "mcpServers": config }).to_string());
    args
}

/// TOML 문자열 — JSON 문자열 표기는 TOML 기본 문자열로도 읽힌다. DEL 만 JSON 이 그대로 두고 TOML 이 거절해 따로 이스케이프
fn toml(value: &str) -> String {
    Value::String(value.to_string())
        .to_string()
        .replace('\u{7f}', "\\u007f")
}

/// codex — `-c mcp_servers.<이름>.<키>=<TOML 값>` 로 config.toml 을 덮는다. 채팅 thread 는 `approvalPolicy never` 라
/// Codex 가 승인이 필요한 MCP 도구 호출을 거절한다 — `default_tools_approval_mode="approve"` 로 미리 허용한다(모르는 판은 키를 무시한다)
pub fn codex_mcp_args(servers: &[McpServer]) -> Vec<String> {
    let mut args = Vec::new();
    for s in servers.iter().filter(|s| s.enabled) {
        let key = format!("mcp_servers.{}", s.name);
        args.extend([
            "-c".to_string(),
            format!("{key}.default_tools_approval_mode=\"approve\""),
        ]);
        match s.kind {
            McpKind::Http => args.extend(["-c".to_string(), format!("{key}.url={}", toml(&s.url))]),
            McpKind::Stdio => {
                let list = s.args.iter().map(|a| toml(a)).collect::<Vec<_>>().join(",");
                args.extend([
                    "-c".to_string(),
                    format!("{key}.command={}", toml(&s.command)),
                    "-c".to_string(),
                    format!("{key}.args=[{list}]"),
                ]);
                if !s.env.is_empty() {
                    let env = s
                        .env
                        .iter()
                        .map(|(k, v)| format!("{}={}", toml(k), toml(v)))
                        .collect::<Vec<_>>()
                        .join(",");
                    args.extend(["-c".to_string(), format!("{key}.env={{{env}}}")]);
                }
            }
        }
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_enabled_servers_ride_and_their_rules_join_the_allowed_tools() {
        let servers = normalize_mcp_servers(Some(&json!([
            {"name": "docs", "kind": "http", "url": "https://d.example/mcp"},
            {"name": "off", "enabled": false, "kind": "stdio", "command": "x"},
            {"name": "docs", "kind": "stdio", "command": "dup"},
            {"name": "bad name", "kind": "stdio", "command": "x"},
            {"name": "nocmd", "kind": "stdio"},
            {"name": "badurl", "kind": "http", "url": "ftp://x"}
        ])));
        assert_eq!(
            servers.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            ["docs", "off"]
        );
        let base = vec!["--allowedTools".to_string(), "Read,Glob,Grep".to_string()];
        let args = claude_mcp_args(&servers, &base);
        assert_eq!(args[1], "Read,Glob,Grep,mcp__docs__*");
        assert_eq!(args[2], "--mcp-config");
        let config: Value = serde_json::from_str(&args[3]).unwrap();
        assert_eq!(
            config,
            json!({"mcpServers": {"docs": {"type": "http", "url": "https://d.example/mcp"}}})
        );
        assert_eq!(claude_mcp_args(&servers[1..], &base), base);
    }

    #[test]
    fn codex_gets_each_enabled_server_as_toml_overrides() {
        let servers = normalize_mcp_servers(Some(&json!([
            {"name": "docs", "kind": "http", "url": "https://d.example/mcp"},
            {"name": "local", "kind": "stdio", "command": "node", "args": ["s.js", "a\"b"], "env": {"K": "v"}},
            {"name": "bare", "kind": "stdio", "command": "x"},
            {"name": "off", "enabled": false, "kind": "stdio", "command": "x"}
        ])));
        assert_eq!(
            codex_mcp_args(&servers),
            [
                "-c",
                r#"mcp_servers.docs.default_tools_approval_mode="approve""#,
                "-c",
                r#"mcp_servers.docs.url="https://d.example/mcp""#,
                "-c",
                r#"mcp_servers.local.default_tools_approval_mode="approve""#,
                "-c",
                r#"mcp_servers.local.command="node""#,
                "-c",
                r#"mcp_servers.local.args=["s.js","a\"b"]"#,
                "-c",
                r#"mcp_servers.local.env={"K"="v"}"#,
                "-c",
                r#"mcp_servers.bare.default_tools_approval_mode="approve""#,
                "-c",
                r#"mcp_servers.bare.command="x""#,
                "-c",
                "mcp_servers.bare.args=[]",
            ]
        );
    }

    #[test]
    fn toml_strings_escape_quotes_newlines_backslashes_and_del() {
        assert_eq!(toml("a\"b\nc\\d]e\u{7f}"), r#""a\"b\nc\\d]e\u007f""#);
    }

    #[test]
    fn a_stdio_server_carries_its_command_args_and_env() {
        let servers = normalize_mcp_servers(Some(&json!([
            {"name": "local", "kind": "stdio", "command": "node", "args": ["s.js", "--x"], "env": {"TOKEN_FILE": "/t"}}
        ])));
        let args = claude_mcp_args(&servers, &[]);
        assert_eq!(args[..2], ["--allowedTools", "mcp__local__*"]);
        let config: Value = serde_json::from_str(&args[3]).unwrap();
        assert_eq!(
            config,
            json!({"mcpServers": {"local": {"type": "stdio", "command": "node", "args": ["s.js", "--x"], "env": {"TOKEN_FILE": "/t"}}}})
        );
    }
}
