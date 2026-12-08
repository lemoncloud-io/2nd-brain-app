//! 로컬 모델 감지 — ollama 가 이 PC 에서 응답하면 그 모델을 pi·opencode 모델 목록에 넣는다(사용자가 켤 것은 없다).
//! 감지는 짧게(300ms) — 꺼져 있으면 바로 연결 거절, 멈춰 있어도 상태 확인을 오래 막지 않는다. ui-hangul-ignore: 개발자 주석

use std::time::Duration;

use doki_engine::local::{LocalModel, LocalModels};
use serde_json::Value;

use crate::resolve::Env;

/// ollama 주소를 바꾼다(시험·다른 포트) — 없으면 [`DEFAULT_OLLAMA_URL`]
pub const OLLAMA_URL_ENV: &str = "DOKI_OLLAMA_URL";
pub const DEFAULT_OLLAMA_URL: &str = "http://127.0.0.1:11434";
pub const DETECT_TIMEOUT: Duration = Duration::from_millis(300);

pub fn ollama_base(env: &Env) -> String {
    env.get(OLLAMA_URL_ENV)
        .map(|u| u.trim().trim_end_matches('/').to_string())
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| DEFAULT_OLLAMA_URL.to_string())
}

/// `GET /api/tags` 응답 → 도구를 쓸 수 있는 모델만(에이전트로 돌리므로). `capabilities` 가 없는 옛 판은 임베딩 모델만 뺀다
pub fn parse_ollama_tags(body: &str, base: &str) -> Option<LocalModels> {
    let value: Value = serde_json::from_str(body).ok()?;
    let models: Vec<LocalModel> = value
        .get("models")?
        .as_array()?
        .iter()
        .filter_map(|m| {
            let id = m.get("name").and_then(Value::as_str)?.to_string();
            let caps: Option<Vec<&str>> = m
                .get("capabilities")
                .and_then(Value::as_array)
                .map(|c| c.iter().filter_map(Value::as_str).collect());
            let usable = match &caps {
                Some(caps) => caps.contains(&"tools"),
                None => !id.contains("embed"),
            };
            let has = |cap: &str| caps.as_ref().is_some_and(|c| c.contains(&cap));
            usable.then(|| LocalModel {
                context: m
                    .get("details")
                    .and_then(|d| d.get("context_length"))
                    .and_then(Value::as_u64),
                reasoning: has("thinking"),
                vision: has("vision"),
                id,
            })
        })
        .filter(|m| doki_settings::is_valid_model_name(&m.id))
        .collect();
    (!models.is_empty()).then(|| LocalModels {
        base: base.to_string(),
        models,
    })
}

/// ollama 가 응답하고 쓸 모델이 있으면 그 목록 — 꺼짐·느림·오류는 모두 None
pub async fn detect_local_models(env: &Env) -> Option<LocalModels> {
    let base = ollama_base(env);
    let url = format!("{base}/api/tags");
    let body = tokio::task::spawn_blocking(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(DETECT_TIMEOUT))
            // 이 PC 의 서버다 — 시스템 프록시로 보내지 않는다
            .proxy(None)
            .build()
            .into();
        agent
            .get(&url)
            .call()
            .ok()?
            .body_mut()
            .read_to_string()
            .ok()
    })
    .await
    .ok()??;
    parse_ollama_tags(&body, &base)
}
