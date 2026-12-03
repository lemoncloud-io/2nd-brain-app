//! GitHub 주소 둘 — API 와 웹(로그인). 시험은 가짜 서버로 덮는다: `SECOND_BRAIN_GITHUB_API`·`SECOND_BRAIN_GITHUB_WEB`
//! (Electron 판 e2e 와 같은 이름). 배포본은 이 환경 변수를 두지 않으므로 늘 github.com 이다.
//! ui-hangul-ignore: 개발자 주석

/// 공개값이다(public client). 배포본을 바꾸지 않고 시험하려면 `GITHUB_CLIENT_ID` 로 덮는다
pub const CLIENT_ID: &str = "Ov23li3YAoajBS8zWOgs";

/// 첫 실행 보관함 템플릿 저장소(`owner/name`) — 시험은 API 주소를 가짜 서버로 덮어 같은 경로로 받는다
pub const VAULT_TEMPLATE: &str = "lemoncloud-io/doki";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoints {
    pub api: String,
    pub web: String,
    pub client_id: String,
}

fn trimmed(value: String) -> String {
    value.trim_end_matches('/').to_string()
}

impl Endpoints {
    pub fn new(api: impl Into<String>, web: impl Into<String>) -> Self {
        Self {
            api: trimmed(api.into()),
            web: trimmed(web.into()),
            client_id: CLIENT_ID.into(),
        }
    }

    /// 실행 환경에서 — 덮는 값이 없으면 github.com
    pub fn from_env() -> Self {
        let var = |key: &str| std::env::var(key).ok().filter(|v| !v.is_empty());
        let mut endpoints = Self::new(
            var("SECOND_BRAIN_GITHUB_API").unwrap_or_else(|| "https://api.github.com".into()),
            var("SECOND_BRAIN_GITHUB_WEB").unwrap_or_else(|| "https://github.com".into()),
        );
        if let Some(id) = var("GITHUB_CLIENT_ID") {
            endpoints.client_id = id;
        }
        endpoints
    }
}

impl Default for Endpoints {
    fn default() -> Self {
        Self::from_env()
    }
}
