//! 로그인한 GitHub 계정 — 앱이 만드는 커밋의 작성자가 된다(Electron 판 `github/user.ts`).
//! ui-hangul-ignore: 개발자 주석

use std::sync::LazyLock;
use std::time::Duration;

use doki_git::GithubUser;
use regex::Regex;
use serde_json::Value;

use crate::Endpoints;
use crate::api::request;

/// GitHub 아이디 규칙(영문·숫자·하이픈, 하이픈으로 시작하지 않음, 39자 이하) — git 인자로 들어가므로 이 밖은 받지 않는다
static LOGIN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9-]{0,38}$").expect("login pattern"));

/// GitHub 아이디(조직 이름 포함)로 쓸 수 있는 글자인가
pub fn is_login(value: &str) -> bool {
    LOGIN.is_match(value)
}

pub fn parse_github_user(raw: &Value) -> Option<GithubUser> {
    let login = raw.get("login")?.as_str()?;
    if !is_login(login) {
        return None;
    }
    let id = raw.get("id")?.as_u64().filter(|id| *id > 0)?;
    // JS 의 안전한 정수 범위 — Electron 판과 같은 판정
    if id > 9_007_199_254_740_991 {
        return None;
    }
    Some(GithubUser {
        login: login.into(),
        id,
    })
}

/// 로그인 토큰으로 `GET /user` — 읽지 못하면 None(커밋은 앱 이름으로 남는다). 로그인 마무리가 기다리므로 5초
pub fn fetch_github_user(endpoints: &Endpoints, token: Option<&str>) -> Option<GithubUser> {
    let reply = request(
        endpoints,
        token,
        "GET",
        "/user",
        None,
        Duration::from_secs(5),
    )
    .ok()?;
    (reply.status == 200)
        .then(|| parse_github_user(&reply.body))
        .flatten()
}
