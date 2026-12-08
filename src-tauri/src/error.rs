//! 명령 오류 — 렌더러는 `code` 로 사전 문구를 고르고, `detail` 은 "자세히" 에 접어 둔다(플랜 Boundaries). ui-hangul-ignore: 주석

use serde::Serialize;
use specta::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum ErrorCode {
    /// settings.json 을 쓰지 못했다(디스크 가득·권한) — 읽지 못해 덮어쓰기를 멈춘 경우도 여기다
    SettingsWrite,
    /// 열린 보관함이 없다
    NoVault,
    /// 보관함 밖·숨김 폴더·빈 경로
    BadPath,
    /// 앱에 실린 git 을 찾지 못했다 — 앱 파일이 손상됐다(다시 설치)
    GitMissing,
    /// 파일 트리를 읽지 못했다(권한)
    TreeFailed,
    PageUnreadable,
    /// 저장 중 파일·git 실패 — detail 에 원문
    SaveFailed,
    MdOnly,
    TextOnly,
    /// 위키화·확정·노트 쓰기 중 — detail 은 그 활동(ingest·finalize·note)
    EditLocked,
    IngestBusy,
    NoDefaultBranch,
    DraftPending,
    TeamPending,
    ConflictPending,
    MidMerge,
    FileGone,
    FileChanged,
    /// 문서 기록을 읽지 못했다(git 실패) — detail 에 원문
    HistoryFailed,
    /// 그 문서의 기록에 없는 버전
    VersionMissing,
    VersionFailed,
    /// 위키 목록·문서 목록·태그·검색이 보관함 파일을 읽지 못했다(권한) — detail 에 원문
    ListFailed,
    DocsFailed,
    TagsFailed,
    SearchFailed,
    GraphFailed,
    MentionsFailed,
    /// 엔진 CLI 가 이 컴퓨터에 없다 — detail 은 엔진 이름(Claude·Codex)
    CliNotInstalled,
    /// 엔진 CLI 파일은 있는데 띄우지 못했다 — detail 첫 줄은 엔진 이름, 다음 줄은 원문
    CliSpawnFailed,
    /// 엔진에 로그인돼 있지 않다 — detail 은 엔진 이름
    LoginNeeded,
    /// 로그인 창을 띄우지 못했다 — detail 에 원문
    LoginFailed,
    /// 로그아웃이 실패했다 — detail 에 원문
    LogoutFailed,
    /// pi·opencode 모델 목록을 읽지 못했다 — detail 에 CLI 원문
    ModelsFailed,
    /// 진단 정보를 쓰지 못했다(디스크 가득·권한) — detail 에 원문
    ExportFailed,
    /// 개발자 모드가 꺼져 있어 개발자 손잡이를 거절했다
    DeveloperModeOff,
    /// 개발자 도구를 열지 못했다(배포본에 없음) — detail 에 원문
    DevtoolsFailed,
    /// 그 미니앱이 보관함에 없거나 manifest 가 틀렸다 — detail 은 앱 id 와 까닭
    MiniAppMissing,
    /// 미니앱 창을 띄우지 못했다 — detail 에 원문
    MiniAppOpenFailed,
    /// 승인 카드의 답을 전달하지 못했다(다른 보관함의 대화·세션 없음) — 화면은 카드를 되살린다
    PermissionUndelivered,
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

    pub fn bare(code: ErrorCode) -> Self {
        Self::new(code, "")
    }

    /// 렌더러가 읽는 code 이름(kebab) — 다른 결과 모양에 실을 때
    pub fn code_name(&self) -> String {
        serde_json::to_value(self.code)
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default()
    }
}
