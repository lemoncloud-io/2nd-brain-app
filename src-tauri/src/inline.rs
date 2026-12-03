//! 선택 영역 고치기가 쥐는 것 — 한 번에 하나만 도는 고치기 자리와 그 엔진(Electron 판 `chat-handlers.ts` 의
//! `inlineEngine`·`inlineVault`). 엔진을 만들기 전에 온 멈추기도 기억해 두었다가 만들자마자 멈춘다.
//! 보관함을 옮기면 옛 보관함 일을 끊는다. ui-hangul-ignore: 주석

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use doki_chat::inline_edit::InlineEditFailure;

/// 도는 고치기 하나 — 합치기 제안과 같은 모양(멈추기를 엔진 전에도 기억한다)
pub use crate::lint::CancelableRun as InlineRun;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
pub struct InlineDesk {
    running: Mutex<Option<Arc<InlineRun>>>,
}

impl InlineDesk {
    /// 자리를 잡는다 — 다른 보관함이 고치는 중이면 그렇다고, 같은 보관함이면 다른 글을 고치는 중이라고 거절한다
    pub fn begin(&self, vault: &Path) -> Result<Arc<InlineRun>, InlineEditFailure> {
        let mut running = lock(&self.running);
        if let Some(run) = running.as_ref() {
            return Err(if run.vault == vault {
                InlineEditFailure::OtherEditing
            } else {
                InlineEditFailure::OtherVaultEditing
            });
        }
        let run = Arc::new(InlineRun::new(vault));
        *running = Some(Arc::clone(&run));
        Ok(run)
    }

    pub fn end(&self, run: &Arc<InlineRun>) {
        let mut running = lock(&self.running);
        if running.as_ref().is_some_and(|r| Arc::ptr_eq(r, run)) {
            *running = None;
        }
    }

    /// 고치던 보관함 일만 끊는다 — 보관함 없는 창은 아무것도 끊지 않는다
    pub fn cancel(&self, vault: &Path) {
        if let Some(run) = lock(&self.running).as_ref()
            && run.vault == vault
        {
            run.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cancel_before_the_engine_exists_is_remembered_for_that_vault_only() {
        let desk = InlineDesk::default();
        let run = desk.begin(Path::new("/v")).unwrap();
        desk.cancel(Path::new("/w"));
        assert!(!run.is_canceled());
        desk.cancel(Path::new("/v"));
        assert!(run.is_canceled());
    }

    #[test]
    fn one_edit_at_a_time_and_the_slot_frees_when_it_ends() {
        let desk = InlineDesk::default();
        let run = desk.begin(Path::new("/v")).unwrap();
        assert_eq!(
            desk.begin(Path::new("/v")).err(),
            Some(InlineEditFailure::OtherEditing)
        );
        assert_eq!(
            desk.begin(Path::new("/w")).err(),
            Some(InlineEditFailure::OtherVaultEditing)
        );
        desk.end(&run);
        assert!(desk.begin(Path::new("/w")).is_ok());
    }
}
