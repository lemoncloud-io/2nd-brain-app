//! 엔진 CLI(Claude·Codex) — 찾기·로그인 상태·로그인·로그아웃·앱이 직접 설치·계정 사용량
//! (Electron 판 `src/main/cli/*`·`src/main/usage/usage-service.ts`). 화면 문구는 만들지 않는다 — 종류와 원문만 내고
//! 렌더러 사전이 문장을 만든다. ui-hangul-ignore: 개발자 주석

pub mod claude;
pub mod codex;
pub mod install;
pub mod local;
pub mod models;
pub mod resolve;
pub mod usage;

use serde::Serialize;
use specta::Type;

pub use doki_settings::EngineKind;

/// 왜 CLI 를 못 쓰나 — 문구는 렌더러 사전(`engineMain.cli.notInstalled`·`spawnFailed`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum MissingKind {
    NotInstalled,
    /// 파일은 있는데 띄우지 못했다(권한 등) — 미설치로 뭉개면 다시 설치해도 안 풀린다
    SpawnFailed,
}

/// 찾은 CLI, 또는 못 찾은 사유
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(untagged)]
pub enum CliInfo {
    Found {
        path: String,
        version: String,
    },
    Missing {
        missing: bool,
        kind: MissingKind,
        label: String,
        /// SpawnFailed 의 원문(후보 경로: 오류)
        detail: String,
    },
}

impl CliInfo {
    pub fn path(&self) -> Option<&str> {
        match self {
            Self::Found { path, .. } => Some(path),
            Self::Missing { .. } => None,
        }
    }
}

/// 로그인 상태. `unknown` 은 "물어봤지만 대답을 못 알아들었다" — 미로그인과 구별해야 한다
/// (합치면 통하지 않는 로그인 버튼만 보이는 막다른 길이 된다)
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AuthState {
    pub logged_in: bool,
    pub email: Option<String>,
    pub auth_method: Option<String>,
    pub unknown: bool,
}

/// 설정에서 고른 엔진 CLI 의 설치·로그인 상태
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct EngineStatus {
    pub engine: EngineKind,
    pub cli: CliInfo,
    pub auth: AuthState,
}
