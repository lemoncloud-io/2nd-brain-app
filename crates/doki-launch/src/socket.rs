//! doki-mcp → Doki 요청 통로. 경계는 "같은 사용자의 다른 프로세스만 닿는다" — unix 는 앱 데이터 폴더 안 소켓(폴더 0700·
//! 파일 0600), Windows 는 이름 있는 파이프. HTTP 가 아니라 웹 페이지는 닿지 못한다. 요청은 선언된 도구 id 하나뿐이고
//! 실행 여부는 받는 쪽(Doki)이 확인 화면으로 정한다. 줄 하나 JSON 요청 → 줄 하나 JSON 답.
//! 이름은 보관함마다 다르다 — 새 창 프로세스가 같은 앱 데이터 폴더를 써도 겹치지 않는다.
//! ui-hangul-ignore: 개발자 주석

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub vault: String,
    pub id: String,
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// 실패 종류 — `declined`·`unknown`·`noRun`·`programMissing`·`exited`·`timeout`·`busy`·`otherVault` …
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

impl Reply {
    pub fn opened(url: String) -> Self {
        Self {
            ok: true,
            url: Some(url),
            kind: None,
        }
    }

    pub fn failed(kind: impl Into<String>) -> Self {
        Self {
            ok: false,
            url: None,
            kind: Some(kind.into()),
        }
    }
}
