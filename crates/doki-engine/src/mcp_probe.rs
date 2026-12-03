//! MCP 서버 연결 확인 — 저장한 서버가 닿는지 본다(Electron 판 `engine/mcp-probe.ts`).
//! stdio 는 `initialize` 악수 한 번을 시간 제한 안에 받는지, http 는 주소에 닿기만 본다(상태 코드는 묻지 않는다).
//! 실패는 종류로 내고 화면 문장은 렌더러 사전이 만든다. 띄운 프로세스는 어떤 결과든 그룹째 끝내고 거둔다.
//! ui-hangul-ignore: 개발자 주석

use std::process::Stdio;
use std::time::Duration;

use serde::Serialize;
use specta::Type;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

use crate::mcp::{McpKind, McpServer};
use crate::process::kill_tree;

/// 옛 판과 같은 10초
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);
/// 줄바꿈 없이 이만큼 쏟으면 말이 아니라 소음으로 본다
const MAX_REPLY_BYTES: usize = 65_536;

/// 닿지 않은 이유
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ProbeFailure {
    /// http — 시간 안에 답이 없다
    UrlTimeout,
    /// http — 네트워크·DNS 에서 막혔다(거절 응답은 닿은 것이다)
    Unreachable,
    /// stdio — 명령을 띄우지 못했다
    SpawnFailed,
    /// stdio — 시간 안에 악수 답이 없다
    CommandTimeout,
    /// stdio — 줄바꿈 없는 소음만 쏟는다
    BadReply,
    /// stdio — 답하기 전에 꺼졌다
    Exited,
}

/// 서버 하나를 시험한다 — 끝나면 띄운 프로세스는 남지 않는다
pub async fn probe_mcp(server: &McpServer, timeout: Duration) -> Result<(), ProbeFailure> {
    match server.kind {
        McpKind::Http => probe_http(server.url.clone(), timeout).await,
        McpKind::Stdio => probe_stdio(server, timeout).await,
    }
}

async fn probe_http(url: String, timeout: Duration) -> Result<(), ProbeFailure> {
    let asked = tokio::task::spawn_blocking(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            // 404·405 같은 거절도 응답을 받은 것이다
            .http_status_as_error(false)
            .build()
            .into();
        agent.get(&url).call().map(|_| ())
    })
    .await;
    match asked {
        Ok(Ok(())) => Ok(()),
        Ok(Err(ureq::Error::Timeout(_))) => Err(ProbeFailure::UrlTimeout),
        Ok(Err(_)) | Err(_) => Err(ProbeFailure::Unreachable),
    }
}

fn initialize_line() -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "doki-probe", "version": "0" }
            }
        })
    )
}

/// `result` 가 든 JSON 한 줄이 있는가
fn has_result(line: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(line)
        .ok()
        .is_some_and(|msg| msg.get("result").is_some())
}

async fn probe_stdio(server: &McpServer, timeout: Duration) -> Result<(), ProbeFailure> {
    let mut cmd = Command::new(&server.command);
    cmd.args(&server.args)
        .envs(&server.env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    // 묶음의 우두머리로 — 서버가 띄운 하위 프로세스까지 그룹째 끝낸다
    #[cfg(unix)]
    cmd.process_group(0);
    #[cfg(windows)]
    cmd.creation_flags(crate::process::CREATE_NO_WINDOW);
    let mut child = cmd.spawn().map_err(|_| ProbeFailure::SpawnFailed)?;
    let pid = child.id();
    let (Some(mut stdin), Some(mut stdout)) = (child.stdin.take(), child.stdout.take()) else {
        kill_tree(pid);
        let _ = child.wait().await;
        return Err(ProbeFailure::SpawnFailed);
    };
    let outcome = tokio::time::timeout(timeout, async {
        // 먼저 꺼진 자식의 EPIPE 는 읽기 쪽이 `Exited` 로 판정한다
        let _ = stdin.write_all(initialize_line().as_bytes()).await;
        let _ = stdin.flush().await;
        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            match stdout.read(&mut chunk).await {
                Ok(0) | Err(_) => return Err(ProbeFailure::Exited),
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
            // 덜 온 마지막 줄은 다음 chunk 를 기다린다
            let complete = buf.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
            if String::from_utf8_lossy(&buf[..complete])
                .lines()
                .any(has_result)
            {
                return Ok(());
            }
            if complete == 0 && buf.len() > MAX_REPLY_BYTES {
                return Err(ProbeFailure::BadReply);
            }
            buf.drain(..complete);
        }
    })
    .await;
    kill_tree(pid);
    let _ = child.wait().await;
    outcome.unwrap_or(Err(ProbeFailure::CommandTimeout))
}
