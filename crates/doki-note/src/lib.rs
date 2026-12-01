//! 채팅 노트 쓰기 한 번의 앞뒤(Electron 판 `main/note`) — 실행 전 보관함 상태를 적어 두고, 실행 뒤 바뀐 파일을 판정한다.
//! 범위 밖 변경은 되돌리고 범위 안 추적 파일은 `note:` 커밋 하나로 남긴다. 변경 카드는 통째로·고친 곳(hunk) 하나씩
//! `undo:` 커밋으로 되돌린다. 리더의 "바뀐 곳"(이번 답·오늘·어제 기준)도 같은 실행 기록을 기준으로 읽는다.
//! ui-hangul-ignore: 개발자 주석

pub mod changes;
pub mod desk;
pub mod line_diff;
pub mod pure;
pub mod run;
pub mod save;
pub mod scope;
pub mod store;
pub mod types;

pub use desk::{Activity, Holder, NoteDesk, PreparedNote};
pub use run::{HunkPick, NoteRun, NoteRuns, mark_pruned};
pub use types::*;
