//! 노트 쓰기 창구 — 활동 칸(위키화·확정과 배타)·보관함 git 잠금을 잡고 [`NoteRuns`] 를 부른다(Electron 판 `createNoteRuns` 의
//! activity·withVaultGit 부분). 앱이 하나 만들고 채팅 서비스와 명령이 같이 쓴다. ui-hangul-ignore: 개발자 주석

use std::any::Any;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use doki_git::Git;
use doki_vault::{VaultKind, vault_kind_of};

use crate::changes::doc_changes;
use crate::run::{HunkPick, NoteRun, NoteRuns};
use crate::types::{
    ChangeSet, ChangeSince, DocChanges, HunkRejectOutcome, HunkReview, NoteRefusal,
    NoteUndoOutcome, ReadonlyReason,
};

/// 보관함을 쓰는 일을 이미 쥔 쪽
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holder {
    /// 다른 대화의 노트 쓰기·되돌리기
    Note,
    /// 위키화·확정
    Other,
}

/// 보관함 활동 칸 — 노트 쓰기 칸을 잡으면 놓을 때까지 쥐고 있을 값을 돌려준다
pub trait Activity: Send + Sync {
    fn begin_note(&self, vault: &Path) -> Result<Box<dyn Any + Send>, Holder>;
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct NoteDesk {
    runs: NoteRuns,
    git: Arc<Git>,
    git_lock: Arc<Mutex<()>>,
    activity: Arc<dyn Activity>,
    /// 같은 카드를 연달아 눌러도 한 번씩 차례로 — 뒤의 것은 남은 파일이 없어 같은 결과를 본다
    undoing: Mutex<()>,
}

/// 준비된 노트 실행 — 끝날 때까지 활동 칸을 쥔다
pub struct PreparedNote {
    run: NoteRun,
    _hold: Box<dyn Any + Send>,
    git: Arc<Git>,
    git_lock: Arc<Mutex<()>>,
}

impl PreparedNote {
    pub fn id(&self) -> &str {
        self.run.id()
    }

    pub fn ignored_only(&self) -> bool {
        self.run.ignored_only()
    }

    pub fn saw(&mut self, path: &str) {
        self.run.saw(path);
    }

    pub fn used(&mut self, tool: &str) {
        self.run.used(tool);
    }

    /// 판정·되돌림·커밋 뒤 활동 칸을 놓는다
    pub fn finish(self) -> Option<ChangeSet> {
        let _git = lock(&self.git_lock);
        self.run.finish(&self.git)
    }
}

impl NoteDesk {
    pub fn new(
        runs: NoteRuns,
        git: Arc<Git>,
        git_lock: Arc<Mutex<()>>,
        activity: Arc<dyn Activity>,
    ) -> Self {
        Self {
            runs,
            git,
            git_lock,
            activity,
            undoing: Mutex::new(()),
        }
    }

    pub fn runs(&self) -> &NoteRuns {
        &self.runs
    }

    /// 노트 실행을 준비한다 — 쓸 수 없으면 이번 답을 읽기 전용으로 돌릴 이유
    pub fn prepare(
        &self,
        vault: &Path,
        conversation: &str,
    ) -> Result<PreparedNote, ReadonlyReason> {
        // 읽기 중심 폴더에는 노트 실행 기반(추적·스냅샷·커밋)이 없다 — 활동 칸을 잡기 전에 거절한다
        if vault_kind_of(vault) != Some(VaultKind::Full) {
            return Err(ReadonlyReason::Generic);
        }
        let hold = self
            .activity
            .begin_note(vault)
            .map_err(|holder| match holder {
                Holder::Note => ReadonlyReason::NoteBusy,
                Holder::Other => ReadonlyReason::WikiBusy,
            })?;
        let _git = lock(&self.git_lock);
        let run = self.runs.begin(&self.git, vault, conversation)?;
        Ok(PreparedNote {
            run,
            _hold: hold,
            git: Arc::clone(&self.git),
            git_lock: Arc::clone(&self.git_lock),
        })
    }

    /// 카드를 통째로 되돌린다 — 도는 노트 실행이 이 쓰기를 AI 변경으로 읽지 않게 같은 활동 칸을 잡는다
    pub fn undo(&self, vault: &Path, change_id: &str, conversation: &str) -> NoteUndoOutcome {
        let _one = lock(&self.undoing);
        let Ok(_hold) = self.activity.begin_note(vault) else {
            return NoteUndoOutcome::Failed {
                reason: NoteRefusal::Busy,
            };
        };
        let _git = lock(&self.git_lock);
        self.runs.undo(&self.git, vault, change_id, conversation)
    }

    pub fn review(
        &self,
        vault: &Path,
        change_id: &str,
        conversation: &str,
        rel: &str,
    ) -> HunkReview {
        let _git = lock(&self.git_lock);
        self.runs
            .review(&self.git, vault, change_id, conversation, rel)
    }

    pub fn reject_hunk(
        &self,
        vault: &Path,
        change_id: &str,
        conversation: &str,
        rel: &str,
        index: usize,
        hash: &str,
    ) -> HunkRejectOutcome {
        let Ok(_hold) = self.activity.begin_note(vault) else {
            return HunkRejectOutcome::Failed {
                reason: NoteRefusal::Busy,
            };
        };
        let _git = lock(&self.git_lock);
        self.runs.reject_hunk(
            &self.git,
            vault,
            &HunkPick {
                change_id,
                conversation,
                rel,
                index,
                hash,
            },
        )
    }

    /// 앱이 노트를 쓰다 꺼졌으면 그 실행을 마무리한다 — 대화마다 붙일 끊긴 카드
    pub fn recover(&self, vault: &Path) -> Vec<(String, ChangeSet)> {
        let _git = lock(&self.git_lock);
        self.runs.recover(&self.git, vault)
    }

    pub fn has(&self, vault: &Path, change_id: &str) -> bool {
        self.runs.has(vault, change_id)
    }

    pub fn doc_changes(
        &self,
        vault: &Path,
        rel: &str,
        since: &ChangeSince,
        now: i64,
    ) -> DocChanges {
        doc_changes(&self.git, self.runs.store(), vault, rel, since, now)
    }
}
