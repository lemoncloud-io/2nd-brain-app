//! 노트 쓰기가 화면·저장소와 주고받는 모양 — 실패·막은 것은 문장 대신 종류(화면이 사전 문장으로 바꾼다).
//! ui-hangul-ignore: 개발자 주석

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum ChangeKind {
    Created,
    Edited,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum ChangeState {
    Undone,
    Kept,
}

/// 채팅 한 번이 남긴 파일 하나
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChangeFile {
    pub rel: String,
    pub kind: ChangeKind,
    pub tracked: bool,
    pub after_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<ChangeState>,
}

/// 변경 카드의 막은 것 한 줄 — 무엇을 왜 그대로 두거나 되돌렸는지(옛 판 `noteRun.blocked.*` 문장)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Blocked {
    /// 실행 중에 생긴 폴더라 그대로 두었다
    NewFolder { rel: String },
    /// 실행 중에 생긴 파일이라(엔진이 쓴 것이 아니라) 그대로 두었다
    NewFile { rel: String },
    /// 되돌리지 못했다
    Failed { rel: String },
    /// 지우려 한 파일을 되살렸다
    Restored { rel: String },
    /// 승인 대기 중이라 쓸 수 없어 되돌렸다
    Pending { rel: String },
    /// 쓸 수 없는 곳이라 되돌렸다
    Denied { rel: String },
    /// 보관함 밖에 쓰려 했다
    Outside { path: String },
    /// 쓸 수 없는 곳에 쓰려 했다
    DeniedTry { rel: String },
    /// 노트는 저장했지만 커밋하지 못했다
    NotCommitted,
    /// 되돌렸지만 커밋하지 못했다
    UndoNotCommitted,
    /// 쓴 파일을 확인하지 못했다
    Unchecked,
    /// 되돌리지 못한 파일이 있다
    UndoPartial,
    /// Electron 판이 문장으로 저장한 줄 — 옛 대화를 읽을 때만 생긴다
    Legacy { text: String },
}

/// 옛 판 대화 파일의 `blocked` 는 문장 배열이다 — 문장은 `Legacy` 로 읽어 카드를 잃지 않는다
fn de_blocked<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Vec<Blocked>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Line {
        Kind(Blocked),
        Text(String),
    }
    let lines = Vec::<Line>::deserialize(de)?;
    Ok(lines
        .into_iter()
        .map(|line| match line {
            Line::Kind(kind) => kind,
            Line::Text(text) => Blocked::Legacy { text },
        })
        .collect())
}

/// 채팅 쓰기 한 번의 결과(변경 카드)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChangeSet {
    pub id: String,
    pub files: Vec<ChangeFile>,
    #[serde(default, deserialize_with = "de_blocked")]
    #[specta(type = Vec<Blocked>)]
    pub blocked: Vec<Blocked>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interrupted: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undone: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pruned: Option<bool>,
}

impl ChangeSet {
    pub fn push_blocked(&mut self, line: Blocked) {
        push_once(&mut self.blocked, line);
    }
}

pub fn push_once(lines: &mut Vec<Blocked>, line: Blocked) {
    if !lines.contains(&line) {
        lines.push(line);
    }
}

/// 노트를 쓰지 않고 읽기만 하는 이유 — 답 앞 알림 한 줄
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum ReadonlyReason {
    /// 읽기 중심으로 연 폴더(뼈대 없음)
    Generic,
    /// 위키 초안 만들기·확정이 보관함을 쓰는 중
    WikiBusy,
    /// 다른 대화가 노트를 쓰는 중
    NoteBusy,
    /// 병합·되감기 중이거나 기본 브랜치를 모른다
    Stuck,
    /// git 기록이 없는 보관함
    NoGit,
    /// 보관함 상태를 읽지 못했다
    ReadFailed,
    /// 편집을 먼저 저장하지 못했다
    SaveFailed,
}

/// 되돌리기·고친 곳 검토가 안 되는 이유
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum NoteRefusal {
    /// 되돌릴 기록이 지워졌다(없는 기록·다른 대화의 카드·모양이 틀린 id)
    Gone,
    /// 위키화나 다른 답이 보관함을 쓰는 중
    Busy,
    /// 승인을 기다리는 위키화가 있다(작업 브랜치)
    Pending,
    /// 보관함이 정리 중(병합·되감기)
    Stuck,
    /// 되돌리지 못했다
    Failed,
    /// 이미 되돌렸거나 그 뒤에 고쳐 두었다
    Done,
    /// 답이 쓴 뒤에 사람이 고쳤다
    Edited,
    /// 답 전 내용을 찾지 못했다
    NoBase,
    /// 그 사이 문서가 바뀌었다
    Moved,
}

/// 통째 되돌리기 결과
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum NoteUndoOutcome {
    Done { changes: ChangeSet },
    Failed { reason: NoteRefusal },
}

/// 고친 곳 하나 — `line` 은 지금 문서에서 시작하는 줄(1부터)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ChangeHunk {
    pub line: u32,
    pub removed: Vec<String>,
    pub added: Vec<String>,
}

/// 고친 곳 검토 — 답이 쓴 그대로일 때만 나눈다. `hash` 는 견준 내용의 sha256
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum HunkReview {
    Ready {
        hunks: Vec<ChangeHunk>,
        hash: String,
    },
    Unavailable {
        reason: NoteRefusal,
    },
}

/// 고친 곳 하나 되돌리기 결과
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum HunkRejectOutcome {
    Done {
        changes: ChangeSet,
        review: HunkReview,
    },
    Failed {
        reason: NoteRefusal,
    },
}

/// "바뀐 곳" 의 기준 시점 — 이번 답 / 오늘 아침 / 어제 아침
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ChangeSince {
    Change { id: String },
    Today,
    Yesterday,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct AddedLines {
    pub from: u32,
    pub to: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct RemovedText {
    pub after: u32,
    pub text: String,
}

/// "바뀐 곳" 을 보이지 못하는 이유
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum ChangesUnavailable {
    NotFound,
    Gone,
    Failed,
    TooBig,
    NoBaseToday,
    NoBaseYesterday,
    /// 견주는 사이에 문서가 바뀌었다
    ChangedMidway,
}

/// 기준 이후 바뀐 곳 — 줄 번호는 지금 문서 기준(1부터), `hash` 는 견준 내용의 sha256(읽기 결과와 같은 값)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum DocChanges {
    Ready {
        added: Vec<AddedLines>,
        removed: Vec<RemovedText>,
        hash: String,
    },
    Unavailable {
        reason: ChangesUnavailable,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_sentence_lines_and_new_kinds_both_read() {
        let card: ChangeSet = serde_json::from_value(serde_json::json!({
            "id": "x",
            "files": [],
            "blocked": ["노트는 저장했지만 커밋하지 못했어요", {"kind": "new-file", "rel": "a.md"}]
        }))
        .unwrap();
        assert_eq!(
            card.blocked,
            vec![
                Blocked::Legacy {
                    text: "노트는 저장했지만 커밋하지 못했어요".into()
                },
                Blocked::NewFile { rel: "a.md".into() }
            ]
        );
    }
}
