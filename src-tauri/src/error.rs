//! 명령 오류 — 렌더러는 `code` 로 사전 문구를 고르고, `detail` 은 "자세히" 에 접어 둔다(플랜 Boundaries). ui-hangul-ignore: 주석

use serde::Serialize;
use specta::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum ErrorCode {
    /// settings.json 을 쓰지 못했다(디스크 가득·권한) — 읽지 못해 덮어쓰기를 멈춘 경우도 여기다
    SettingsWrite,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct CommandError {
    pub code: ErrorCode,
    /// 원문(경로·OS 오류) — 화면에는 접어 둔다
    pub detail: String,
}

impl CommandError {
    pub fn new(code: ErrorCode, detail: impl std::fmt::Display) -> Self {
        Self {
            code,
            detail: detail.to_string(),
        }
    }
}
