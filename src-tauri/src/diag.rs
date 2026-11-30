//! 문제 해결 칸(Electron 판 diagnostics/install.ts·developer-mode.ts·ipc/diagnostics-handlers.ts 의 상태 몫).
//! 기록 파일(<앱 데이터>/logs/main.log)·렌더러 오류 상한·개발자 모드·내보내기 한 번에 하나. 창·대화상자는 AppState 의 손잡이가 띄운다.
//! ui-hangul-ignore: 주석

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use doki_diagnostics::{
    KEEP, Level, LogFile, Logger, MAX_BYTES, RendererReport, ReportGate, normalize_report,
};
use serde::{Deserialize, Serialize};
use specta::Type;

/// 저장 대화상자 문구 — 화면 사전의 말을 어댑터가 넘긴다(Rust 에 화면 문구를 두지 않는다)
#[derive(Debug, Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SaveText {
    pub title: String,
    pub file_name: String,
}

/// 개발자 모드를 켜기 전에 묻는 창의 문구
#[derive(Debug, Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmText {
    pub title: String,
    pub detail: String,
    pub confirm: String,
    pub cancel: String,
}

/// 개발자 모드와 성능 기록 상태 — 성능 기록은 Tauri 판에 없어 늘 null
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsState {
    pub developer_mode: bool,
    pub trace_started_at: Option<f64>,
}

/// 렌더러 오류 루프가 기록을 채우지 않게 — 10초에 50건
const REPORT_MAX: u32 = 50;
const REPORT_WINDOW: Duration = Duration::from_secs(10);

pub struct DiagDesk {
    logger: Arc<Logger>,
    gate: Mutex<ReportGate>,
    developer: AtomicBool,
    exporting: Mutex<()>,
    started: Instant,
}

impl DiagDesk {
    pub fn new(data_dir: &Path, home: Option<String>, developer: bool) -> Self {
        let logger = Logger::new(
            LogFile::new(data_dir.join("logs"), "main", MAX_BYTES, KEEP),
            home,
        );
        let desk = Self {
            logger: Arc::new(logger),
            gate: Mutex::new(ReportGate::new(REPORT_MAX, REPORT_WINDOW, Instant::now())),
            developer: AtomicBool::new(false),
            exporting: Mutex::new(()),
            started: Instant::now(),
        };
        desk.set_developer(developer);
        desk
    }

    pub fn logger(&self) -> &Arc<Logger> {
        &self.logger
    }

    /// 렌더러 오류 한 건 — 모양을 거르고 상한 안이면 [renderer] 로 남긴다. 가림은 로거가 한다
    pub fn report(&self, raw: &RendererReport) {
        let answer = self
            .gate
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take(Instant::now());
        if let Some(count) = answer.suppressed {
            self.logger
                .warn("renderer", &format!("{count} reports suppressed"));
        }
        if !answer.take {
            return;
        }
        let report = normalize_report(raw);
        let message = match &report.stack {
            Some(stack) => format!("{} {stack}", report.message),
            None => report.message,
        };
        self.logger.log(report.level, "renderer", &message);
    }

    pub fn developer_mode(&self) -> bool {
        self.developer.load(Ordering::SeqCst)
    }

    /// 메모리 값과 기록 수준 — 저장은 부르는 쪽이 먼저 한다
    pub fn set_developer(&self, on: bool) {
        self.developer.store(on, Ordering::SeqCst);
        self.logger
            .set_level(if on { Level::Debug } else { Level::Info });
    }

    pub fn state(&self) -> DiagnosticsState {
        DiagnosticsState {
            developer_mode: self.developer_mode(),
            trace_started_at: None,
        }
    }

    /// 내보내기는 한 번에 하나 — 두 곳에서 눌러도 저장 창이 겹쳐 뜨지 않는다
    pub fn try_export(&self) -> Option<MutexGuard<'_, ()>> {
        match self.exporting.try_lock() {
            Ok(guard) => Some(guard),
            Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }

    pub fn uptime_seconds(&self) -> u64 {
        self.started.elapsed().as_secs()
    }
}

/// 폴더를 파일 관리자로 연다 — 실패면 원문
pub fn open_in_file_manager(path: &Path) -> Result<(), String> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    match std::process::Command::new(program).arg(path).status() {
        // explorer 는 열어도 1 로 끝날 때가 있다
        Ok(status) if status.success() || cfg!(windows) => Ok(()),
        Ok(status) => Err(format!("{program} exited with {status}")),
        Err(err) => Err(format!("{program}: {err}")),
    }
}

/// Dock 배지 — 받을 팀 변경 수. None 은 배지를 지운다
pub fn dock_badge(behind: u64) -> Option<u32> {
    (behind > 0).then(|| u32::try_from(behind).unwrap_or(u32::MAX))
}

/// macOS 창 닫기 = 숨기기 — 종료(⌘Q·업데이트 설치) 중이면 닫는다. Windows·Linux 는 닫으면 끝난다
pub fn hides_on_close(platform: crate::Platform, quitting: bool) -> bool {
    platform == crate::Platform::Darwin && !quitting
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Platform;

    #[test]
    fn only_a_mac_window_hides_and_only_until_quit() {
        assert!(hides_on_close(Platform::Darwin, false));
        assert!(!hides_on_close(Platform::Darwin, true));
        assert!(!hides_on_close(Platform::Win32, false));
        assert!(!hides_on_close(Platform::Linux, false));
    }

    #[test]
    fn the_badge_is_the_behind_count_or_nothing() {
        assert_eq!(dock_badge(0), None);
        assert_eq!(dock_badge(3), Some(3));
    }
}
