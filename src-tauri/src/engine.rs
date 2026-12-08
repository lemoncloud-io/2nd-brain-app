//! 엔진 CLI 상태와 원샷 엔진 팩토리 — Electron 판 `ipc/handlers.ts` getEngineStatus·`engine/create-engine.ts`.
//! 용도마다 프로필·모델·MCP 가 다르다: 위키화는 쓰기, 점검·초안·선택 영역 고치기는 보관함 읽기뿐이고 웹 도구가 없다.
//! MCP 도구는 선택 영역 고치기만 쓴다. 설정은 만들 때마다 읽는다 — 저장한 값이 재시작 없이 다음 실행에 쓰인다.
//! ui-hangul-ignore: 주석

use std::path::PathBuf;

use doki_cli::claude::claude_auth_status;
use doki_cli::codex::codex_auth_status;
use doki_cli::models::models_auth_status;
use doki_cli::resolve::{Env, resolve_cli, with_cli_dir};
use doki_cli::{AuthState, CliInfo, EngineKind, EngineStatus, MissingKind};
use doki_engine::codex::codex_oneshot;
use doki_engine::mcp::{McpServer, normalize_mcp_servers};
use doki_engine::oneshot::{OneShot, Profile, claude_oneshot};
use doki_engine::pi::{pi_oneshot, write_pi_extension};

use crate::error::{CommandError, ErrorCode};
use crate::state::AppState;

/// 한 번 돌고 끝나는 실행의 용도 — 채팅(질의·노트 쓰기·대화 압축)은 켜 둔 세션이 돈다(s15)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineRun {
    Ingest,
    Lint,
    /// 위키 초안 — 읽기만, 파일·INDEX·run-log 는 앱이 코드로 쓴다
    Draft,
    /// 선택 영역 고치기 — 채팅 모델·MCP 그대로, 웹 도구만 없다
    Aside,
}

impl EngineRun {
    fn profile(self) -> Profile {
        match self {
            Self::Ingest => Profile::Ingest,
            Self::Lint => Profile::Lint,
            Self::Draft => Profile::Draft,
            Self::Aside => Profile::Query,
        }
    }
}

/// 설치·로그인을 확인한 엔진 CLI — kind 는 그 확인 시점의 설정 엔진이다
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineCli {
    pub kind: EngineKind,
    pub path: PathBuf,
}

/// 못 쓰는 CLI 를 명령 오류로 — 문구는 렌더러 사전(`engineMain.cli.*`·`loginNeeded`)
pub fn missing_error(cli: &CliInfo) -> Option<CommandError> {
    let CliInfo::Missing {
        kind,
        label,
        detail,
        ..
    } = cli
    else {
        return None;
    };
    Some(match kind {
        MissingKind::NotInstalled => CommandError::new(ErrorCode::CliNotInstalled, label),
        // 이름과 원문을 한 줄씩 — 어댑터가 첫 줄을 이름으로 읽는다
        MissingKind::SpawnFailed => {
            CommandError::new(ErrorCode::CliSpawnFailed, format!("{label}\n{detail}"))
        }
    })
}

/// 엔진 상태에서 엔진을 만들 CLI 를 고른다 — 없거나 미로그인이면 사용자에게 보일 사유
pub fn engine_cli_of(status: &EngineStatus) -> Result<EngineCli, CommandError> {
    if let Some(err) = missing_error(&status.cli) {
        return Err(err);
    }
    if !status.auth.logged_in {
        return Err(CommandError::new(
            ErrorCode::LoginNeeded,
            status.engine.label(),
        ));
    }
    let path = status.cli.path().unwrap_or_default();
    Ok(EngineCli {
        kind: status.engine,
        path: PathBuf::from(path),
    })
}

/// 설정에서 고른 엔진 CLI 의 설치·로그인 상태. 상태를 못 읽은 것과 로그아웃은 다르다(`unknown`)
pub async fn engine_status(state: &AppState) -> EngineStatus {
    let settings = state.load_settings();
    let engine = settings.engine_settings().engine;
    let env = state.cli_env();
    let override_path = match engine {
        // 로그인을 띄운 경로가 먼저다 — 그다음 환경 변수
        EngineKind::Claude => settings
            .claude_path()
            .or_else(|| env.get(engine.override_env()).cloned()),
        EngineKind::Codex | EngineKind::Pi | EngineKind::Opencode => {
            env.get(engine.override_env()).cloned()
        }
    };
    let cli = resolve_cli(engine, override_path.as_deref(), &env).await;
    let Some(path) = cli.path() else {
        return EngineStatus {
            engine,
            cli,
            auth: AuthState::default(),
        };
    };
    let auth = match engine {
        EngineKind::Claude => claude_auth_status(path, &env).await,
        EngineKind::Codex => codex_auth_status(path, &env).await,
        // provider 마다 로그인이 따로다 — 쓸 수 있는 모델이 있으면 준비됨
        EngineKind::Pi | EngineKind::Opencode => {
            models_auth_status(state.models(), engine, path, &env).await
        }
    };
    let auth = auth.unwrap_or_else(|err| {
        crate::doki_warn!("could not read the {} login status: {err}", engine.name());
        AuthState {
            unknown: true,
            ..AuthState::default()
        }
    });
    EngineStatus { engine, cli, auth }
}

/// 슬라이스 s03 이 opencode 원샷으로 바꾼다 — 그 전까지는 띄울 실행 파일이 없어 엔진 실패로 끝난다
fn not_wired_oneshot(
    _cli: PathBuf,
    profile: Profile,
    model: Option<&str>,
    mcp: &[McpServer],
    env: Option<Vec<(String, String)>>,
) -> OneShot {
    claude_oneshot(PathBuf::new(), profile, model, mcp, env)
}

/// pi 에 MCP 서버를 넘길 확장 파일 — 켜 둔 서버가 있을 때만 앱 데이터 폴더에 쓴다. 못 쓰면 MCP 없이 돈다
fn pi_extension(state: &AppState, mcp: &[McpServer]) -> Option<PathBuf> {
    if !mcp.iter().any(|s| s.enabled) {
        return None;
    }
    write_pi_extension(state.data_dir())
        .map_err(|err| crate::doki_warn!("could not write the pi extension: {err}"))
        .ok()
}

/// 용도에 맞는 원샷 엔진 — 어떤 엔진·프로필·모델로 돌지는 여기서 정한다. 설정은 만들 때마다 읽는다
pub fn create_engine(state: &AppState, run: EngineRun, cli: &EngineCli) -> OneShot {
    let settings = state.load_settings();
    let engine = settings.engine_settings();
    // 위키 초안만 고급의 다른 모델로 돌 수 있다 — 없으면 모두 같은 모델이다
    let model = match run {
        EngineRun::Draft => engine.draft_model.or(engine.model),
        _ => engine.model,
    };
    let mcp = if run == EngineRun::Aside {
        normalize_mcp_servers(settings.mcp_servers_raw())
    } else {
        Vec::new()
    };
    let mut env: Env = state.cli_env();
    // npm 으로 깐 CLI 는 `#!/usr/bin/env node` — 앱 PATH 에 없는 node 를 CLI 옆 폴더에서 찾는다(상태 확인과 같은 PATH)
    if cli.kind.lists_models() {
        env = with_cli_dir(&env, &cli.path.to_string_lossy());
    }
    let env = Some(env.into_iter().collect());
    let (path, profile, model) = (cli.path.clone(), run.profile(), model.as_deref());
    match cli.kind {
        EngineKind::Claude => claude_oneshot(path, profile, model, &mcp, env),
        EngineKind::Codex => codex_oneshot(path, profile, model, &mcp, env),
        EngineKind::Pi => {
            let extension = pi_extension(state, &mcp);
            pi_oneshot(path, profile, model, &mcp, env, extension.as_deref())
        }
        EngineKind::Opencode => not_wired_oneshot(path, profile, model, &mcp, env),
    }
}
