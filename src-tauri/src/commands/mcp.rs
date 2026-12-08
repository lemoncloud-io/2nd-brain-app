//! MCP 서버 설정(플랜 s34: 읽기·저장·연결 시험)과 보관함 MCP 서버를 다른 AI 에 연결·해제하고 지금 연결을 읽는 명령(플랜 s30) —
//! Claude Code(`claude mcp add --scope user`)·Claude 데스크톱 설정·Codex(`codex mcp add`). 보관함마다 따로 단다 —
//! 다른 보관함의 연결은 그대로 두고 이 보관함의 항목만 더하고 뺀다(이름·찾기 = `doki_mcp::register`).
//! 실패는 종류로 내고 화면 문장은 렌더러 사전(`mcp.*`)이 만든다. 원문은 `detail`.
//! ui-hangul-ignore: 주석

use doki_cli::EngineKind;
use doki_cli::resolve::resolve_cli;
use doki_engine::mcp::{McpServer, normalize_mcp_servers};
use doki_engine::mcp_probe::{ProbeFailure, probe_mcp};
use doki_mcp::register::{
    self, DesktopChange, RegisterError, Registration, install_launcher, launcher_path,
    register_code, register_codex, register_desktop,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;
use std::path::{Path, PathBuf};
use tauri::State;

use crate::error::{CommandError, ErrorCode};
use crate::state::AppState;

/// 어느 AI 에 연결할지
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum McpTarget {
    ClaudeCode,
    ClaudeDesktop,
    Codex,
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
    /// Codex(codex 명령)를 찾지 못했다
    NoCodex,
    /// 이 컴퓨터에 Claude 데스크톱이 없다(설정 자리를 모르거나 설정 폴더가 없다)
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

/// 설정·환경에서 그 AI 의 CLI 를 찾는다 — 로그인을 띄운 경로가 먼저, 그다음 환경 변수, 그다음 흔한 자리
async fn find_cli(state: &AppState, engine: EngineKind) -> Option<PathBuf> {
    let env = state.cli_env();
    let override_path = match engine {
        EngineKind::Claude => state.load_settings().claude_path(),
        EngineKind::Codex | EngineKind::Pi | EngineKind::Opencode => None,
    }
    .or_else(|| env.get(engine.override_env()).cloned());
    resolve_cli(engine, override_path.as_deref(), &env)
        .await
        .path()
        .map(PathBuf::from)
}

fn blocking_failed(err: tauri::Error) -> CommandError {
    crate::doki_warn!("mcp connect task failed: {err}");
    CommandError::bare(ErrorCode::SaveFailed)
}

/// Claude 데스크톱 설정 파일 — 설정 폴더가 없으면 Claude 앱이 없다
fn desktop_config(state: &AppState) -> Option<PathBuf> {
    register::desktop_config_path(state.base_env())
        .filter(|config| config.parent().is_some_and(Path::is_dir))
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
    let Some(bundled) = state.mcp_server().map(Path::to_path_buf) else {
        return failed(McpFailure::NoServer);
    };
    let launcher = match install_launcher(&bundled, state.data_dir()) {
        Ok(path) => path,
        Err(err) => return failed(err.into()),
    };
    let env = state.cli_env();
    let done = match target {
        McpTarget::ClaudeDesktop => {
            let Some(config) = desktop_config(&state) else {
                return failed(McpFailure::NoDesktop);
            };
            tauri::async_runtime::spawn_blocking(move || {
                register_desktop(&config, &launcher, &vault)
                    .map(|change| change != DesktopChange::Unchanged)
            })
            .await
        }
        McpTarget::ClaudeCode => {
            let Some(claude) = find_cli(&state, EngineKind::Claude).await else {
                return failed(McpFailure::NoClaude);
            };
            tauri::async_runtime::spawn_blocking(move || {
                register_code(&claude, &launcher, &vault, &env)
            })
            .await
        }
        McpTarget::Codex => {
            let Some(codex) = find_cli(&state, EngineKind::Codex).await else {
                return failed(McpFailure::NoCodex);
            };
            tauri::async_runtime::spawn_blocking(move || {
                register_codex(&codex, &launcher, &vault, &env)
            })
            .await
        }
    };
    match done.map_err(blocking_failed)? {
        Ok(changed) => Ok(McpConnectOutcome::Connected { target, changed }),
        Err(err) => failed(err.into()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum McpDisconnectOutcome {
    Disconnected { target: McpTarget },
    Failed { reason: McpFailure },
}

/// 그 AI 에서 이 보관함 연결을 뺀다 — 이미 없으면 그대로 성공. 다른 보관함·다른 서버 등록은 건드리지 않는다
#[tauri::command]
#[specta::specta]
pub async fn mcp_disconnect(
    state: State<'_, AppState>,
    target: McpTarget,
) -> Result<McpDisconnectOutcome, CommandError> {
    let gone = |reason: McpFailure| Ok(McpDisconnectOutcome::Failed { reason });
    let Some(vault) = state.vault_dir() else {
        return gone(McpFailure::NoVault);
    };
    let launcher = launcher_path(state.data_dir());
    let env = state.cli_env();
    let done = match target {
        McpTarget::ClaudeDesktop => {
            let Some(config) = desktop_config(&state) else {
                return gone(McpFailure::NoDesktop);
            };
            tauri::async_runtime::spawn_blocking(move || {
                register::unregister_desktop(&config, &launcher, &vault).map(|_| ())
            })
            .await
        }
        McpTarget::ClaudeCode => {
            let Some(claude) = find_cli(&state, EngineKind::Claude).await else {
                return gone(McpFailure::NoClaude);
            };
            tauri::async_runtime::spawn_blocking(move || {
                register::unregister_code(&claude, &launcher, &vault, &env)
            })
            .await
        }
        McpTarget::Codex => {
            let Some(codex) = find_cli(&state, EngineKind::Codex).await else {
                return gone(McpFailure::NoCodex);
            };
            tauri::async_runtime::spawn_blocking(move || {
                register::unregister_codex(&codex, &launcher, &vault, &env)
            })
            .await
        }
    };
    match done.map_err(blocking_failed)? {
        Ok(()) => Ok(McpDisconnectOutcome::Disconnected { target }),
        Err(err) => gone(err.into()),
    }
}

/// 한 AI 의 지금 연결 — 화면이 칸마다 상태와 버튼을 고른다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum McpLink {
    /// 그 AI 가 이 컴퓨터에 없다
    NotInstalled,
    /// 연결이 없다
    Absent,
    /// 이 보관함으로 연결돼 있다
    This,
    /// 이 보관함 연결이 옛 실행 파일을 가리킨다 — 다시 연결하면 고친다
    Stale,
    /// 설정을 읽지 못했다
    Unreadable { detail: String },
}

impl From<Registration> for McpLink {
    fn from(found: Registration) -> Self {
        match found {
            Registration::NotInstalled => Self::NotInstalled,
            Registration::Absent => Self::Absent,
            Registration::This => Self::This,
            Registration::Stale => Self::Stale,
            Registration::Unreadable(detail) => Self::Unreadable { detail },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct McpConnection {
    pub target: McpTarget,
    pub link: McpLink,
}

/// 세 AI 에 이 보관함이 연결돼 있는지 — 설정 파일·CLI 로 읽기만 한다(아무것도 바꾸지 않는다)
#[tauri::command]
#[specta::specta]
pub async fn mcp_connections(
    state: State<'_, AppState>,
) -> Result<Vec<McpConnection>, CommandError> {
    let vault = state.vault_dir();
    let launcher = launcher_path(state.data_dir());
    let env = state.cli_env();
    let desktop = desktop_config(&state);
    let claude = find_cli(&state, EngineKind::Claude).await;
    let codex = find_cli(&state, EngineKind::Codex).await;
    // 설정 파일 읽기와 `codex mcp list` 는 막히는 일이라 한 번에 따로 돈다
    tauri::async_runtime::spawn_blocking(move || {
        let vault = vault.as_deref();
        let read = |servers| register::registration(servers, &launcher, vault);
        let found = [
            (
                McpTarget::ClaudeCode,
                claude.map_or(Registration::NotInstalled, |_| {
                    read(register::code_servers(&env))
                }),
            ),
            (
                McpTarget::ClaudeDesktop,
                desktop.map_or(Registration::NotInstalled, |config| {
                    read(register::read_servers(&config))
                }),
            ),
            (
                McpTarget::Codex,
                codex.map_or(Registration::NotInstalled, |codex| {
                    read(register::codex_servers(&codex, &env))
                }),
            ),
        ];
        found
            .into_iter()
            .map(|(target, found)| McpConnection {
                target,
                link: found.into(),
            })
            .collect()
    })
    .await
    .map_err(blocking_failed)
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
