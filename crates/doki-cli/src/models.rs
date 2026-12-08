//! pi·opencode 의 모델 목록 — 준비 상태(로그인한 provider·API 키가 있나)와 모델 고르기가 같은 목록을 본다.
//! 두 CLI 는 provider 마다 로그인이 따로라 "로그인했나" 대신 "쓸 수 있는 모델이 있나" 를 묻는다. ui-hangul-ignore: 개발자 주석

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use doki_engine::local::LocalModels;
use doki_settings::is_valid_model_name;

use crate::local::detect_local_models;
use crate::resolve::{Env, exec, with_cli_dir};
use crate::{AuthState, EngineKind};

/// 모델 목록은 provider 카탈로그를 네트워크로 받기도 한다(opencode, 실측 3.5초) — 상태 확인보다 넉넉히, 오프라인에서 오래 막지는 않게
pub const LIST_TIMEOUT: Duration = Duration::from_secs(15);
/// 목록을 다시 읽기 전까지 — 채팅·위키화·점검을 시작할 때마다 상태를 묻는다
pub const MODEL_CACHE_TTL: Duration = Duration::from_secs(10 * 60);

/// CLI 가 아는 `provider/model` 목록. Claude·Codex 는 목록을 CLI 에서 읽지 않는다(빈 목록).
/// 목록 명령을 모르는 판·실패는 Err — 화면은 미로그인이 아니라 "모른다" 로 보인다
pub async fn engine_models(
    engine: EngineKind,
    cli: &str,
    env: &Env,
) -> Result<Vec<String>, String> {
    let args: &[&str] = match engine {
        EngineKind::Pi => &["--list-models"],
        EngineKind::Opencode => &["models"],
        EngineKind::Claude | EngineKind::Codex => return Ok(Vec::new()),
    };
    let run = exec(cli, args, &with_cli_dir(env, cli), LIST_TIMEOUT).await;
    if let Some(err) = run.spawn_error {
        return Err(err);
    }
    if run.code != 0 {
        let reason = run.stderr.trim().lines().last().unwrap_or_default();
        return Err(format!(
            "{} {} failed (exit {}): {reason}",
            engine.name(),
            args.join(" "),
            run.code
        ));
    }
    Ok(match engine {
        EngineKind::Pi => parse_pi_models(&run.stdout),
        _ => parse_opencode_models(&run.stdout),
    })
}

/// `pi --list-models` 표(1.6.1 실측: `provider  model  context …` 머리 + 줄마다 칸) — 머리가 없으면 목록도 없다
/// (자격 증명이 없을 때의 안내 문장을 모델로 읽지 않는다)
pub fn parse_pi_models(stdout: &str) -> Vec<String> {
    let mut lines = stdout.lines();
    let header = lines.by_ref().position(|l| {
        let mut cols = l.split_whitespace();
        cols.next() == Some("provider") && cols.next() == Some("model")
    });
    if header.is_none() {
        return Vec::new();
    }
    lines
        .filter_map(|l| {
            let mut cols = l.split_whitespace();
            let id = format!("{}/{}", cols.next()?, cols.next()?);
            is_valid_model_name(&id).then_some(id)
        })
        .collect()
}

/// `opencode models` — 줄마다 `provider/model`. 플러그인이 stdout 에 먼저 쓴 줄(`[claude-mem] …`)은 건너뛴다
pub fn parse_opencode_models(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .map(str::trim)
        .filter(|l| l.contains('/') && is_valid_model_name(l))
        .map(str::to_string)
        .collect()
}

/// 읽은 모델 목록을 잠시 들고 있는다 — 비지 않은 목록만. 빈 목록·실패를 들고 있으면 터미널에서 로그인한 뒤에도
/// 한동안 "준비 안 됨" 으로 남는다
/// (엔진, CLI 경로) → (읽은 때, 목록)
type CachedModels = HashMap<(EngineKind, String), (Instant, Vec<String>)>;

pub struct ModelCache {
    ttl: Duration,
    entries: Mutex<CachedModels>,
    local: Mutex<Option<LocalModels>>,
    /// CLI 목록이 비고 로컬 모델만 있는 (엔진, CLI 경로) — 모델을 안 고른 실행은 첫 로컬 모델로 돈다
    local_only: Mutex<HashSet<(EngineKind, String)>>,
}

impl ModelCache {
    pub fn new(ttl: Duration) -> Self {
        Self {
            ttl,
            entries: Mutex::new(HashMap::new()),
            local: Mutex::new(None),
            local_only: Mutex::new(HashSet::new()),
        }
    }

    /// CLI 가 아는 모델 + 이 PC 의 ollama 모델(`ollama/<이름>`). 로컬 감지는 부를 때마다 한다 — 늦게 켠 ollama 도 바로 뜨게
    pub async fn models(
        &self,
        engine: EngineKind,
        cli: &str,
        env: &Env,
    ) -> Result<Vec<String>, String> {
        if !engine.lists_models() {
            return self.cli_models(engine, cli, env).await;
        }
        // 둘을 같이 — 멈춘 ollama 가 목록 읽기를 300ms 더 늦추지 않게
        let (local, listed) =
            tokio::join!(detect_local_models(env), self.cli_models(engine, cli, env));
        *self.local.lock().unwrap_or_else(PoisonError::into_inner) = local.clone();
        let mut models = listed?;
        {
            let key = (engine, cli.to_string());
            let mut only = self
                .local_only
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if models.is_empty() && local.is_some() {
                only.insert(key);
            } else {
                only.remove(&key);
            }
        }
        for name in local.map(|l| l.names()).unwrap_or_default() {
            if !models.contains(&name) {
                models.push(name);
            }
        }
        Ok(models)
    }

    /// 이 CLI 의 목록을 잊는다 — 다음 `models` 가 CLI 에게 다시 묻는다(터미널에서 로그인한 뒤 "다시 읽기")
    pub fn forget(&self, engine: EngineKind, cli: &str) {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&(engine, cli.to_string()));
    }

    /// 마지막으로 감지한 로컬 모델 — 실행마다 provider 를 덧씌울 때 쓴다(감지를 다시 하지 않는다)
    pub fn local(&self) -> Option<LocalModels> {
        self.local
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// 모델을 안 고른 실행의 모델 — CLI 쪽에 쓸 모델이 없고 로컬 모델만 있으면 첫 로컬 모델(CLI 기본 모델은 자격 증명이 없어 실패한다)
    pub fn local_default(&self, engine: EngineKind, cli: &str) -> Option<String> {
        let only = self
            .local_only
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&(engine, cli.to_string()));
        only.then(|| self.local()?.names().into_iter().next())
            .flatten()
    }

    async fn cli_models(
        &self,
        engine: EngineKind,
        cli: &str,
        env: &Env,
    ) -> Result<Vec<String>, String> {
        let key = (engine, cli.to_string());
        if let Some((at, models)) = self
            .entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            && at.elapsed() < self.ttl
        {
            return Ok(models.clone());
        }
        let models = engine_models(engine, cli, env).await?;
        if !models.is_empty() {
            self.entries
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(key, (Instant::now(), models.clone()));
        }
        Ok(models)
    }
}

/// 준비 상태 — 쓸 수 있는 모델이 하나라도 있으면 준비됨. `pi auth check` 는 provider 하나를 정해야 하고
/// opencode 는 자격 증명 없이 쓰는 무료 모델이 있어 `auth list` 로는 덜 잡힌다 — 모델 고르기와 같은 목록 하나를 본다
pub async fn models_auth_status(
    cache: &ModelCache,
    engine: EngineKind,
    cli: &str,
    env: &Env,
) -> Result<AuthState, String> {
    let models = cache.models(engine, cli, env).await?;
    Ok(AuthState {
        logged_in: !models.is_empty(),
        ..AuthState::default()
    })
}
