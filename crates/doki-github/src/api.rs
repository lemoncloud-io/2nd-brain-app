//! GitHub REST 한 창구 — 토큰 확인·헤더·시간 제한·연결 실패를 한 곳에서 한다(Electron 판 `github/api.ts`).
//! 응답을 어떻게 사람 말로 바꿀지는 부르는 쪽(PR·공개 여부·내 계정)이 정한다.
//! ui-hangul-ignore: 개발자 주석

use std::time::Duration;

use serde_json::Value;

use crate::Endpoints;

/// 멈춘 GitHub 를 화면이 끝없이 기다리지 않게
pub const TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    pub status: u16,
    /// JSON 이 아닌 본문(204 등)은 Null
    pub body: Value,
    /// `x-oauth-scopes` 헤더 — 로그인이 어떤 권한을 받았는지(조직을 읽을 수 있는지 가른다). 없으면 None
    pub scopes: Option<String>,
}

/// login = 토큰이 없어 보내지 않았다 · offline = 보냈는데 닿지 못했다(네트워크·시간 초과)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unreached {
    Login,
    Offline,
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .build()
        .into()
}

fn reply(mut response: ureq::http::Response<ureq::Body>) -> Result<Reply, Unreached> {
    let status = response.status().as_u16();
    let scopes = response
        .headers()
        .get("x-oauth-scopes")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|_| Unreached::Offline)?;
    let body = serde_json::from_str(&text).unwrap_or(Value::Null);
    Ok(Reply {
        status,
        body,
        scopes,
    })
}

/// 웹 주소(로그인)로 폼을 보낸다 — device flow 가 쓴다. 토큰 없이 간다
pub fn post_form(url: &str, form: &[(&str, &str)], timeout: Duration) -> Result<Reply, Unreached> {
    let response = agent(timeout)
        .post(url)
        .header("accept", "application/json")
        .send_form(form.iter().copied())
        .map_err(|_| Unreached::Offline)?;
    reply(response)
}

/// API 주소로 — `token` 이 None 이면 보내지 않고 Login. `anonymous` 는 토큰 없이 묻는 길(공개 여부)
pub fn request(
    endpoints: &Endpoints,
    token: Option<&str>,
    method: &str,
    path: &str,
    body: Option<&Value>,
    timeout: Duration,
) -> Result<Reply, Unreached> {
    let Some(token) = token else {
        return Err(Unreached::Login);
    };
    send(endpoints, Some(token), method, path, body, timeout)
}

/// 토큰 없이 묻는다 — 로그인하지 않은 사람에게 보이는지 볼 때만
pub fn anonymous(endpoints: &Endpoints, path: &str, timeout: Duration) -> Result<Reply, Unreached> {
    send(endpoints, None, "GET", path, None, timeout)
}

fn send(
    endpoints: &Endpoints,
    token: Option<&str>,
    method: &str,
    path: &str,
    body: Option<&Value>,
    timeout: Duration,
) -> Result<Reply, Unreached> {
    let url = format!("{}{path}", endpoints.api);
    let agent = agent(timeout);
    let auth = token.map(|t| format!("Bearer {t}"));
    macro_rules! headers {
        ($req:expr) => {{
            let req = $req
                .header("accept", "application/vnd.github+json")
                .header("x-github-api-version", "2022-11-28")
                .header("user-agent", "doki");
            match &auth {
                Some(value) => req.header("authorization", value.as_str()),
                None => req,
            }
        }};
    }
    let text = body.map(Value::to_string).unwrap_or_default();
    let response = match method {
        "GET" => headers!(agent.get(&url)).call(),
        "POST" => headers!(agent.post(&url))
            .content_type("application/json")
            .send(text.as_bytes()),
        "PATCH" => headers!(agent.patch(&url))
            .content_type("application/json")
            .send(text.as_bytes()),
        "PUT" => headers!(agent.put(&url))
            .content_type("application/json")
            .send(text.as_bytes()),
        "DELETE" => headers!(agent.delete(&url)).call(),
        other => unreachable!("unsupported GitHub method {other}"),
    }
    .map_err(|_| Unreached::Offline)?;
    reply(response)
}
