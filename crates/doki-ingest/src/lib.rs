//! 위키화 — 결정론 준비(작업 브랜치·클리핑 → raw/ 이동·시작 커밋) → AI 초안(읽기 전용 원샷) → 결정론 조립
//! (페이지·토픽·INDEX·TOPIC_MAP·run-log·결과 커밋) → 작업 브랜치 계약 확인. Electron 판 `src/main/ingest/*`·
//! `src/main/engine/work-branch.ts`. 화면 문구는 갖지 않고 실패를 종류로 낸다. ui-hangul-ignore: 개발자 주석

pub mod assemble;
pub mod draft;
pub mod pipeline;
pub mod prepare;
pub mod queue;
pub mod raw_name;
pub mod work_branch;

use serde::Serialize;
use specta::Type;

pub use doki_vault::EditLock;

/// 위키화가 안 된 이유 — 문장은 렌더러 사전이 만든다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum IngestFailure {
    /// 열린 보관함이 없다
    NoVault,
    /// 자료 보관함으로 쓰는 일반 폴더 — 읽기만 한다
    ReadOnlyFolder,
    /// 같은 보관함에서 다른 일이 돈다
    Busy { holder: EditLock },
    /// AI 프로그램을 쓸 수 없다 — 명령 오류 code·detail 그대로(설치·로그인 안내)
    Cli { code: String, detail: String },
    /// main/master 가 없다
    NoDefaultBranch,
    /// 승인을 기다리는 위키 초안 위에 있다
    DraftPending,
    /// 팀이 확인 중인 작업 위에 있다
    TeamPending,
    /// 대기함이 비었다
    NothingQueued,
    /// 시작 전 고친 것을 따로 저장하지 못했다
    SaveBeforeFailed,
    /// 자료를 옮기다 멈췄다 — 자료는 대기함으로 돌아갔다
    PrepareStopped,
    /// 에이전트가 기본 브랜치를 바꿨다
    WikiMoved { default_branch: String },
    /// 작업 브랜치 위에서 끝나지 않았다
    NotCollected,
    /// 커밋된 페이지가 없다
    NoPages,
    /// 대기함에 자료가 남았다
    Leftover { names: Vec<String> },
    /// 초안이 하나도 안 나왔다 — rewound = 자료가 대기함으로 돌아갔다
    NoneWritten { count: u32, rewound: bool },
    /// 초안이 전부 기존 페이지와 겹쳐 탈락했다
    AllOverlap { rewound: bool },
    /// 예상하지 못한 오류 — detail 은 원문, stranded = 되감지 못해 작업 브랜치가 남았다
    Error { detail: String, stranded: bool },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(
    tag = "status",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum IngestOutcome {
    Succeeded {
        branch: String,
    },
    Failed {
        reason: IngestFailure,
    },
    /// rewound = 자료가 대기함으로 돌아갔다(아니면 작업 브랜치가 남아 승인에서 정리)
    Canceled {
        rewound: bool,
    },
}

impl IngestOutcome {
    pub fn failed(reason: IngestFailure) -> Self {
        Self::Failed { reason }
    }
}

/// 위키화 도중 예상하지 못한 실패 — 원문 그대로(옛 판에서 던져지던 예외)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Oops(pub String);

impl<E: std::error::Error> From<E> for Oops {
    fn from(err: E) -> Self {
        Self(err.to_string())
    }
}

pub type Fallible<T> = Result<T, Oops>;

/// UTF-16 단위 길이 — 옛 판 `.length` 와 같은 자
pub(crate) fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// UTF-16 단위로 앞 `n` 만 — 옛 판 `slice(0, n)`(대리쌍은 쪼개지 않고 앞에서 멈춘다)
pub(crate) fn utf16_prefix(s: &str, n: usize) -> &str {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        units += c.len_utf16();
        if units > n {
            return &s[..i];
        }
    }
    s
}

/// 볼트 안 상대 경로 읽기 — 못 읽으면 None(옛 판 `read`)
pub(crate) fn read_rel(vault: &std::path::Path, rel: &str) -> Option<String> {
    std::fs::read(vault.join(rel))
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}
