//! MCP 서버 설정(플랜 s34: 읽기·저장·연결 시험)과 보관함 MCP 서버를 Claude 에 연결하는 명령(플랜 s30) —
//! Claude Code(`claude mcp add --scope user`)·Claude 데스크톱 설정.
//! 실패는 종류로 내고 화면 문장은 렌더러 사전(`mcp.*`)이 만든다. 원문은 `detail`.
//! ui-hangul-ignore: 주석

use doki_cli::EngineKind;
use doki_cli::resolve::resolve_cli;
use doki_engine::mcp::{McpServer, normalize_mcp_servers};
use doki_engine::mcp_probe::{ProbeFailure, probe_mcp};
use doki_mcp::register::{
    self, DesktopChange, RegisterError, install_launcher, register_code, register_desktop,
    server_entry,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;
use tauri::State;

use crate::error::{CommandError, ErrorCode};
use crate::state::AppState;

/// 어느 Claude 에 연결할지
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum McpTarget {
    ClaudeCode,
    ClaudeDesktop,
}

/// 연결하지 못한 이유
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum McpFailure {
    NoVault,
    /// 앱에 MCP 서버 실행 파일이 없다
    NoServer,
    /// Claude Code(claude 명령)를 찾지 못했다
    NoClaude,
    /// 이 OS 에서 Claude 데스크톱 설정 자리를 모른다
    NoDesktop,
    /// Claude 설정 파일을 읽지 못했다 — 건드리지 않았다
    BadConfig {
        detail: String,
    },
    WriteFailed {
        detail: String,
    },
    CliFailed {
        detail: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum McpConnectOutcome {
    /// `changed` = 설정이 바뀌었다(이미 같은 등록이면 false)
    Connected {
        target: McpTarget,
        changed: bool,
    },
    Failed {
        reason: McpFailure,
    },
}

impl From<RegisterError> for McpFailure {
    fn from(err: RegisterError) -> Self {
        match err {
            RegisterError::NoServer => Self::NoServer,
            RegisterError::NoDesktop => Self::NoDesktop,
            RegisterError::BadConfig(detail) => Self::BadConfig { detail },
            RegisterError::WriteFailed(detail) => Self::WriteFailed { detail },
            RegisterError::CliFailed(detail) => Self::CliFailed { detail },
        }
    }
}

fn failed(reason: McpFailure) -> Result<McpConnectOutcome, CommandError> {
    Ok(McpConnectOutcome::Failed { reason })
}

#[tauri::command]
#[specta::specta]
pub async fn mcp_connect(
    state: State<'_, AppState>,
    target: McpTarget,
) -> Result<McpConnectOutcome, CommandError> {
    let Some(vault) = state.vault_dir() else {
        return failed(McpFailure::NoVault);
    };
    let Some(bundled) = state.mcp_server().map(std::path::Path::to_path_buf) else {
        return failed(McpFailure::NoServer);
    };
    let launcher = match install_launcher(&bundled, state.data_dir()) {
        Ok(path) => path,
        Err(err) => return failed(err.into()),
    };
    let blocking_failed = |err: tauri::Error| {
        crate::doki_warn!("mcp connect task failed: {err}");
        CommandError::bare(ErrorCode::SaveFailed)
    };
    match target {
        McpTarget::ClaudeDesktop => {
            let Some(config) = register::desktop_config_path(state.base_env()) else {
                return failed(McpFailure::NoDesktop);
            };
            let entry = server_entry(&launcher, &vault);
            let done =
                tauri::async_runtime::spawn_blocking(move || register_desktop(&config, &entry))
                    .await
                    .map_err(blocking_failed)?;
            match done {
                Ok(change) => Ok(McpConnectOutcome::Connected {
                    target,
                    changed: change != DesktopChange::Unchanged,
                }),
                Err(err) => failed(err.into()),
            }
        }
        McpTarget::ClaudeCode => {
            let env = state.cli_env();
            let override_path = state
                .load_settings()
                .claude_path()
                .or_else(|| env.get(EngineKind::Claude.override_env()).cloned());
            let cli = resolve_cli(EngineKind::Claude, override_path.as_deref(), &env).await;
            let Some(claude) = cli.path().map(std::path::PathBuf::from) else {
                return failed(McpFailure::NoClaude);
            };
            let done = tauri::async_runtime::spawn_blocking(move || {
                register_code(&claude, &launcher, &vault, &env)
            })
            .await
            .map_err(blocking_failed)?;
            match done {
                Ok(()) => Ok(McpConnectOutcome::Connected {
                    target,
                    changed: true,
                }),
                Err(err) => failed(err.into()),
            }
        }
    }
}

/// 저장된 목록 — 못 쓰는 항목은 읽을 때도 버린다
#[tauri::command]
#[specta::specta]
pub fn mcp_get_servers(state: State<'_, AppState>) -> Vec<McpServer> {
    normalize_mcp_servers(state.load_settings().mcp_servers_raw())
}

/// 화면 입력 — JSON 글로 받는다(모양을 믿지 않는 raw 입력이라 `serde_json::Value` 를 쓰고 싶지만 바인딩이 못 만든다).
/// 읽지 못하는 글은 저장하지 않고 지금 목록을 돌려준다(있던 서버를 지우지 않는다).
/// 정리해 저장하고 실제로 저장된 값을 돌려준다. 비밀 값은 진단 기록에서 가린다
#[tauri::command]
#[specta::specta]
pub fn mcp_set_servers(
    state: State<'_, AppState>,
    servers_json: String,
) -> Result<Vec<McpServer>, CommandError> {
    let Ok(raw) = serde_json::from_str::<Value>(&servers_json) else {
        return Ok(normalize_mcp_servers(
            state.load_settings().mcp_servers_raw(),
        ));
    };
    let kept = normalize_mcp_servers(Some(&raw));
    let stored = serde_json::to_value(&kept).unwrap_or(Value::Array(Vec::new()));
    state.update_settings(|s| s.set_mcp_servers_raw(stored.clone()))?;
    doki_diagnostics::remember_secrets(doki_diagnostics::mcp_secret_values(Some(&stored)));
    Ok(kept)
}

/// 연결 시험 결과 — 문장은 화면이 사전으로 만든다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum McpProbeOutcome {
    Ok,
    /// 서버 이름이 비었다
    NoName,
    /// 저장된 서버가 아니다
    NotSaved,
    Failed {
        reason: ProbeFailure,
    },
}

/// 저장된 서버 하나가 닿는지 직접 확인한다 — 시간 제한 안에 끝나고 띄운 프로세스는 남지 않는다
#[tauri::command]
#[specta::specta]
pub async fn mcp_probe_server(
    state: State<'_, AppState>,
    name: String,
) -> Result<McpProbeOutcome, CommandError> {
    if name.is_empty() {
        return Ok(McpProbeOutcome::NoName);
    }
    let saved = normalize_mcp_servers(state.load_settings().mcp_servers_raw());
    let Some(server) = saved.into_iter().find(|s| s.name == name) else {
        return Ok(McpProbeOutcome::NotSaved);
    };
    Ok(match probe_mcp(&server, state.mcp_probe_timeout()).await {
        Ok(()) => McpProbeOutcome::Ok,
        Err(reason) => McpProbeOutcome::Failed { reason },
    })
}
