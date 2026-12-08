//! 로컬 모델(ollama) — 앱이 감지한 모델을 실행마다 provider 로 덧씌운다(사용자의 pi·opencode 설정 파일은 건드리지 않는다).
//! 감지는 `doki-cli` 가 하고, 앱은 그 결과를 CLI 환경의 [`LOCAL_MODELS_ENV`] 에 실어 넘긴다 — 원샷·켜 둔 채팅이 같은 길로 받는다.
//! 받는 쪽은 [`take_local_models`] 로 꺼내 지우므로 CLI 에는 닿지 않는다. ui-hangul-ignore: 개발자 주석

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// 앱 → 엔진 실행: 감지한 로컬 모델(JSON). CLI 에 넘기기 전에 지운다
pub const LOCAL_MODELS_ENV: &str = "DOKI_LOCAL_MODELS";
/// 두 엔진에서 로컬 모델이 쓰는 provider 이름 — 모델 목록에는 `ollama/<이름>` 으로 뜬다
pub const OLLAMA_PROVIDER: &str = "ollama";
/// 창 크기를 모를 때 — ollama 기본 문맥 창
const FALLBACK_CONTEXT: u64 = 32_768;
const MAX_OUTPUT: u64 = 8_192;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalModel {
    /// ollama 이름 그대로 — `qwen3:4b`
    pub id: String,
    pub context: Option<u64>,
    pub reasoning: bool,
    pub vision: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalModels {
    /// ollama 주소 — `http://127.0.0.1:11434`
    pub base: String,
    pub models: Vec<LocalModel>,
}

impl LocalModels {
    /// 모델 목록에 넣을 이름 — `ollama/qwen3:4b`
    pub fn names(&self) -> Vec<String> {
        self.models
            .iter()
            .map(|m| format!("{OLLAMA_PROVIDER}/{}", m.id))
            .collect()
    }

    fn openai_base(&self) -> String {
        format!("{}/v1", self.base.trim_end_matches('/'))
    }
}

/// 환경에서 로컬 모델을 꺼내고 그 항목을 지운다 — 없거나 비었거나 깨졌으면 None
pub fn take_local_models(env: &mut Vec<(String, String)>) -> Option<LocalModels> {
    let raw = env
        .iter()
        .find(|(k, _)| k == LOCAL_MODELS_ENV)
        .map(|(_, v)| v.clone());
    env.retain(|(k, _)| k != LOCAL_MODELS_ENV);
    serde_json::from_str::<LocalModels>(&raw?)
        .ok()
        .filter(|l| !l.models.is_empty())
}

/// opencode `OPENCODE_CONFIG_CONTENT` 의 `provider.ollama` — OpenAI 호환 주소(opencode 문서의 ollama 예)
pub fn opencode_local_provider(local: &LocalModels) -> Value {
    let models: Map<String, Value> = local
        .models
        .iter()
        .map(|m| (m.id.clone(), json!({ "name": m.id })))
        .collect();
    json!({
        "npm": "@ai-sdk/openai-compatible",
        "name": "Ollama",
        "options": { "baseURL": local.openai_base() },
        "models": models,
    })
}

/// pi 확장의 `registerProvider("ollama", …)` 값 — 모델마다 창·출력·비용(0)을 적어야 한다(pi docs/custom-provider.md)
pub fn pi_local_provider(local: &LocalModels) -> Value {
    let models: Vec<Value> = local
        .models
        .iter()
        .map(|m| {
            let input = if m.vision {
                json!(["text", "image"])
            } else {
                json!(["text"])
            };
            json!({
                "id": m.id,
                "name": m.id,
                "reasoning": m.reasoning,
                "input": input,
                "cost": { "input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0 },
                "contextWindow": m.context.unwrap_or(FALLBACK_CONTEXT),
                "maxTokens": MAX_OUTPUT,
            })
        })
        .collect();
    json!({
        "name": "Ollama",
        "baseUrl": local.openai_base(),
        "apiKey": "ollama",
        "api": "openai-completions",
        "models": models,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn qwen() -> LocalModels {
        LocalModels {
            base: "http://127.0.0.1:11434/".into(),
            models: vec![LocalModel {
                id: "qwen3:4b".into(),
                context: Some(262_144),
                reasoning: true,
                vision: false,
            }],
        }
    }

    #[test]
    fn the_env_entry_is_taken_out_so_the_cli_never_sees_it() {
        let mut env = vec![
            ("PATH".to_string(), "/bin".to_string()),
            (
                LOCAL_MODELS_ENV.to_string(),
                serde_json::to_string(&qwen()).unwrap(),
            ),
        ];
        assert_eq!(take_local_models(&mut env), Some(qwen()));
        assert_eq!(env, [("PATH".to_string(), "/bin".to_string())]);
        let mut broken = vec![(LOCAL_MODELS_ENV.to_string(), "{".to_string())];
        assert_eq!(take_local_models(&mut broken), None);
        assert!(broken.is_empty());
        let empty = LocalModels {
            models: vec![],
            ..qwen()
        };
        let mut none = vec![(
            LOCAL_MODELS_ENV.to_string(),
            serde_json::to_string(&empty).unwrap(),
        )];
        assert_eq!(take_local_models(&mut none), None);
    }

    #[test]
    fn both_overlays_point_at_the_openai_compatible_endpoint() {
        let local = qwen();
        assert_eq!(local.names(), ["ollama/qwen3:4b"]);
        let oc = opencode_local_provider(&local);
        assert_eq!(oc["options"]["baseURL"], "http://127.0.0.1:11434/v1");
        assert_eq!(oc["models"]["qwen3:4b"]["name"], "qwen3:4b");
        let pi = pi_local_provider(&local);
        assert_eq!(pi["baseUrl"], "http://127.0.0.1:11434/v1");
        assert_eq!(pi["api"], "openai-completions");
        assert_eq!(pi["models"][0]["contextWindow"], 262_144);
        assert_eq!(pi["models"][0]["reasoning"], true);
        assert_eq!(pi["models"][0]["input"], json!(["text"]));
    }
}
