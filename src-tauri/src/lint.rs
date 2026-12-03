//! AI 점검·합치기 제안이 쥐는 것 — 무거운 작업 칸(보관함이 달라도 한 번에 하나), 도는 점검 엔진, 도는 합치기 제안.
//! 보관함을 옮기면 옛 보관함 일을 끊는다(Electron 판 `cancelAiWorkForVaultSwitch`). ui-hangul-ignore: 주석

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use doki_engine::oneshot::OneShot;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 무거운 작업 칸을 쥔 동안 — 놓으면 비운다
pub struct HeavyGuard(Arc<Mutex<bool>>);

impl Drop for HeavyGuard {
    fn drop(&mut self) {
        *lock(&self.0) = false;
    }
}

/// 도는 원샷 일 하나(합치기 제안·선택 영역 고치기) — 엔진을 만들기 전에 온 멈추기도 기억해 두었다가 만들자마자 멈춘다
pub struct CancelableRun {
    pub vault: PathBuf,
    canceled: AtomicBool,
    engine: Mutex<Option<Arc<OneShot>>>,
}

impl CancelableRun {
    pub fn new(vault: &Path) -> Self {
        Self {
            vault: vault.to_path_buf(),
            canceled: AtomicBool::new(false),
            engine: Mutex::new(None),
        }
    }

    pub fn cancel(&self) {
        self.canceled.store(true, Ordering::SeqCst);
        if let Some(engine) = lock(&self.engine).as_ref() {
            engine.cancel();
        }
    }

    pub fn is_canceled(&self) -> bool {
        self.canceled.load(Ordering::SeqCst)
    }

    pub fn set_engine(&self, engine: Arc<OneShot>) {
        let mut slot = lock(&self.engine);
        if self.is_canceled() {
            engine.cancel();
        }
        *slot = Some(engine);
    }
}

#[derive(Default)]
pub struct LintDesk {
    heavy: Arc<Mutex<bool>>,
    ai: Mutex<Option<(PathBuf, Arc<OneShot>)>>,
    merging: Mutex<Option<Arc<CancelableRun>>>,
}

impl LintDesk {
    /// 무거운 작업 칸 — 차 있으면 None
    pub fn claim_heavy(&self) -> Option<HeavyGuard> {
        let mut busy = lock(&self.heavy);
        if *busy {
            return None;
        }
        *busy = true;
        Some(HeavyGuard(Arc::clone(&self.heavy)))
    }

    pub fn start_ai(&self, vault: &Path, engine: &Arc<OneShot>) {
        *lock(&self.ai) = Some((vault.to_path_buf(), Arc::clone(engine)));
    }

    pub fn end_ai(&self, engine: &Arc<OneShot>) {
        let mut ai = lock(&self.ai);
        if ai.as_ref().is_some_and(|(_, e)| Arc::ptr_eq(e, engine)) {
            *ai = None;
        }
    }

    /// 점검 중인 보관함 일만 끊는다
    pub fn cancel_ai(&self, vault: &Path) {
        if let Some((dir, engine)) = lock(&self.ai).as_ref()
            && dir == vault
        {
            engine.cancel();
        }
    }

    /// 제안 하나만 — 같은 보관함의 앞 요청은 멈추고 자리를 넘겨받는다. 다른 보관함이 만들고 있으면 None
    pub fn begin_merge(&self, vault: &Path) -> Option<Arc<CancelableRun>> {
        let mut merging = lock(&self.merging);
        if let Some(run) = merging.as_ref() {
            if run.vault != vault {
                return None;
            }
            run.cancel();
        }
        let run = Arc::new(CancelableRun::new(vault));
        *merging = Some(Arc::clone(&run));
        Some(run)
    }

    pub fn end_merge(&self, run: &Arc<CancelableRun>) {
        let mut merging = lock(&self.merging);
        if merging.as_ref().is_some_and(|r| Arc::ptr_eq(r, run)) {
            *merging = None;
        }
    }

    pub fn cancel_merge(&self, vault: &Path) {
        if let Some(run) = lock(&self.merging).as_ref()
            && run.vault == vault
        {
            run.cancel();
        }
    }

    /// 보관함 전환 — 옛 보관함에 묶인 점검·합치기 제안을 끊는다. 다른 보관함 일은 그대로 돈다
    pub fn leave_vault(&self, old: &Path) {
        self.cancel_ai(old);
        self.cancel_merge(old);
    }
}
