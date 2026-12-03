//! 문제 해결 기록 — 가림(redact)·회전하는 기록 파일과 로거(log)·렌더러 오류 보고(report)·진단 정보 묶음(bundle).
//! Electron 판 src/main/diagnostics 를 옮겼다. 파일 쓰기만 하고 창·대화상자는 모른다(앱이 붙인다). ui-hangul-ignore: 주석

pub mod bundle;
pub mod log;
pub mod redact;
pub mod report;

pub use bundle::{LogEntry, build_zip, pick_settings, read_logs, redact_lines, vault_forms};
pub use log::{KEEP, Level, LogFile, Logger, MAX_BYTES, install, installed, now_iso};
pub use redact::{MAX_LINE, mcp_secret_values, redact, remember_secrets};
pub use report::{GateAnswer, MAX_REPORT, RendererReport, Report, ReportGate, normalize_report};
