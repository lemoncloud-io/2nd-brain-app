//! 엔진 CLI 상태와 원샷 엔진 팩토리 — Electron 판 `ipc/handlers.ts` getEngineStatus·`engine/create-engine.ts`.
//! 용도마다 프로필·모델·MCP 가 다르다: 위키화는 쓰기, 점검·초안·선택 영역 고치기는 보관함 읽기뿐이고 웹 도구가 없다.
//! MCP 도구는 선택 영역 고치기만 쓴다. 설정은 만들 때마다 읽는다 — 저장한 값이 재시작 없이 다음 실행에 쓰인다.
//! ui-hangul-ignore: 주석

use std::path::{Path, PathBuf};

use doki_cli::claude::claude_auth_status;
use doki_cli::codex::codex_auth_status;
use doki_cli::models::models_auth_status;
use doki_cli::resolve::{Env, resolve_cli, with_cli_dir};
use doki_cli::{AuthState, CliInfo, EngineKind, EngineStatus, MissingKind};
use doki_engine::codex::codex_oneshot;
use doki_engine::local::LOCAL_MODELS_ENV;
use doki_engine::mcp::normalize_mcp_servers;
use doki_engine::oneshot::{OneShot, Profile, claude_oneshot};
use doki_engine::opencode::opencode_oneshot;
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

/// pi 에 MCP 서버·로컬 모델을 넘길 확장 파일 — 앱 데이터 폴더에 쓴다(넘길 것이 없으면 `pi_oneshot` 이 싣지 않는다).
/// 못 쓰면 MCP·로컬 모델 없이 돈다
pub(crate) fn pi_extension(data_dir: &Path) -> Option<PathBuf> {
    write_pi_extension(data_dir)
        .map_err(|err| crate::doki_warn!("could not write the pi extension: {err}"))
        .ok()
}

/// 모델을 안 골랐고 pi·opencode 에 쓸 모델이 로컬(ollama) 것뿐이면 첫 로컬 모델 — 원샷과 켜 둔 채팅이 같이 쓴다
pub fn default_model(state: &AppState, cli: &EngineCli) -> Option<String> {
    state
        .models()
        .local_default(cli.kind, &cli.path.to_string_lossy())
}

/// 엔진 CLI 를 띄울 환경 — npm 으로 깐 CLI 는 `#!/usr/bin/env node` 라 앱 PATH 에 없는 node 를 CLI 옆 폴더에서 찾는다
/// (상태 확인과 같은 PATH). 원샷과 켜 둔 채팅이 같이 쓴다
/// pi·opencode 는 마지막으로 감지한 로컬 모델도 싣는다(켜 둔 채팅은 열 때의 목록 — 그 뒤 켠 ollama 모델은 새 대화부터) — 엔진이 꺼내 provider 로 덧씌우고 CLI 에는 넘기지 않는다
pub fn engine_env(state: &AppState, cli: &EngineCli) -> Env {
    let env = state.cli_env();
    if !cli.kind.lists_models() {
        return env;
    }
    let mut env = with_cli_dir(&env, &cli.path.to_string_lossy());
    env.remove(LOCAL_MODELS_ENV);
    if let Some(local) = state.models().local()
        && let Ok(json) = serde_json::to_string(&local)
    {
        env.insert(LOCAL_MODELS_ENV.to_string(), json);
    }
    env
}

/// 용도에 맞는 원샷 엔진 — 어떤 엔진·프로필·모델로 돌지는 여기서 정한다. 설정은 만들 때마다 읽는다
pub fn create_engine(state: &AppState, run: EngineRun, cli: &EngineCli) -> OneShot {
    let settings = state.load_settings();
    let engine = settings.engine_settings();
    // 위키 초안만 고급의 다른 모델로 돌 수 있다 — 없으면 모두 같은 모델이다
    let model = match run {
        EngineRun::Draft => engine.draft_model.or(engine.model),
        _ => engine.model,
    }
    .or_else(|| default_model(state, cli));
    let mcp = if run == EngineRun::Aside {
        normalize_mcp_servers(settings.mcp_servers_raw())
    } else {
        Vec::new()
    };
    let env = Some(engine_env(state, cli).into_iter().collect());
    let (path, profile, model) = (cli.path.clone(), run.profile(), model.as_deref());
    match cli.kind {
        EngineKind::Claude => claude_oneshot(path, profile, model, &mcp, env),
        EngineKind::Codex => codex_oneshot(path, profile, model, &mcp, env),
        EngineKind::Pi => {
            let extension = pi_extension(state.data_dir());
            pi_oneshot(path, profile, model, &mcp, env, extension.as_deref())
        }
        EngineKind::Opencode => opencode_oneshot(path, profile, model, &mcp, env),
    }
}
