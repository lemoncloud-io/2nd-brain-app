//! 승인 — 위키화 작업 브랜치를 페이지 단위로 보여 주고, 거절한 페이지를 결정론으로 정리한 뒤 병합 전 검증을
//! 통과해야만 기본 브랜치에 병합한다. 방금 한 병합은 기본 브랜치에 그 뒤 커밋이 없을 때만 되돌린다.
//! 검증 결함·AI 점검 발견은 보관함별 검토 항목으로 모은다. Electron 판 `src/main/review/review-service.ts`·
//! `review-item-store.ts`·`shared/review-sweep.ts`. 화면 문구는 갖지 않고 실패를 종류로 낸다.
//! ui-hangul-ignore: 개발자 주석

pub mod finalize;
pub mod items;
pub mod listing;
pub mod undo;

use serde::{Deserialize, Serialize};
use specta::Type;

pub use doki_vault::EditLock;
pub use finalize::{finalize, finalize_with};
pub use listing::list_pages;
pub use undo::{can_undo_merge, undo_merge};

/// 승인 목록의 페이지 — 이번 실행이 더했거나 고친 위키 문서
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReviewPage {
    pub path: String,
    pub slug: String,
    pub status: PageStatus,
    /// 승인을 기다리는 사이 사람이 고쳤나 — 거절하면 고친 내용까지 사라져 화면이 거절을 잠그고 확정이 막는다
    pub edited: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum PageStatus {
    Added,
    Modified,
}

/// 페이지가 아닌 변경(INDEX·topics·raw·run-log 등). status 는 git name-status 머리글자, from 은 R/C 의 원래 경로
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReviewChange {
    pub path: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub from: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReviewListing {
    pub branch: String,
    pub default_branch: String,
    pub pages: Vec<ReviewPage>,
    pub others: Vec<ReviewChange>,
}

/// 어느 단계의 git 조작이 멈췄나 — 화면은 "위키에 넣지 못했어요"·"도로 빼지 못했어요"
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum GitStep {
    Apply,
    Unapply,
}

/// 승인·되돌리기가 안 된 이유 — 문장은 렌더러 사전이 만든다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum ReviewFailure {
    /// 열린 보관함이 없다
    NoVault,
    /// 자료 보관함으로 쓰는 일반 폴더 — 읽기만 한다
    ReadOnlyFolder,
    /// 번들 git 이 없다(설치본이 깨졌다)
    GitMissing,
    /// 같은 보관함에서 다른 일이 돈다
    Busy { holder: EditLock },
    /// main/master 가 없다
    NoDefaultBranch,
    /// 위키화 결과가 없다(작업 브랜치가 아니다) — 오류가 아니라 빈 상태
    Idle,
    /// raw/·archive/ 를 고치거나 지웠다 — `<머리글자> [<원래 경로> → ]<경로>`
    RawChanged { changes: Vec<String> },
    /// 승인 목록에 없는 경로를 거절하려 했다
    UnknownReject { paths: Vec<String> },
    /// 승인을 기다리는 사이 사람이 고친 페이지를 거절하려 했다 — 거절하면 고친 것까지 사라진다(slug)
    EditedReject { pages: Vec<String> },
    /// 검증을 돌릴 수 없다(보관함 루트가 아니다) — 있어야 하는 폴더
    VerifyUnavailable { expected: Vec<String> },
    /// git 조작이 예외로 멈췄다 — detail 은 원문
    Git { step: GitStep, detail: String },
    /// 위키화 작업 브랜치 이름이 아니다
    NotDraft,
    /// 기본 브랜치 위에 있지 않다 — 이미 되돌렸거나 다른 위키화가 시작됐다
    NoDraftToUndo,
    /// 병합 뒤 기본 브랜치가 또 바뀌었다
    UndoMoved,
    /// 커밋 안 한 변경이 있다
    UnsavedVault,
    /// 팀 저장소가 이미 그 병합을 담고 있다
    UndoPushed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(
    tag = "status",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum ListOutcome {
    Ready { listing: ReviewListing },
    Failed { reason: ReviewFailure },
}

/// 확정 결과 — 팀에 보내기(PR·올리기)는 동기화 슬라이스가 얹는다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(
    tag = "status",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum FinalizeOutcome {
    /// rejected = 거절한 페이지의 slug
    Merged {
        branch: String,
        rejected: Vec<String>,
    },
    /// 병합 전 검증이 막았다 — 결함 원문(영어)
    VerifyFailed {
        defects: Vec<String>,
    },
    Failed {
        reason: ReviewFailure,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(
    tag = "status",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum UndoOutcome {
    Undone { branch: String },
    Failed { reason: ReviewFailure },
}

pub(crate) fn git_failure(step: GitStep, err: impl std::fmt::Display) -> ReviewFailure {
    ReviewFailure::Git {
        step,
        detail: err.to_string().trim().to_string(),
    }
}
