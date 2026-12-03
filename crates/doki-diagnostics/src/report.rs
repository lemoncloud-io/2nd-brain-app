//! 렌더러가 보내는 오류 한 건(Electron 판 renderer-report.ts) — 렌더러 입력이라 모양을 거르고 길이를 자르며,
//! 오류 루프가 기록을 채우지 않게 창마다 상한을 둔다. ui-hangul-ignore: 주석

use std::sync::LazyLock;
use std::time::{Duration, Instant};

use regex::Regex;
use serde::Deserialize;

use crate::log::Level;
use crate::redact::take_chars;

/// message·stack 한 칸의 상한 — 줄 상한보다 넉넉히, 가림 뒤 다시 자른다
pub const MAX_REPORT: usize = 8192;

/// 렌더러가 보낸 그대로 — 칸이 없거나 모양이 달라도 받는다(거르는 건 normalize_report)
#[derive(Debug, Clone, Default, Deserialize, specta::Type)]
pub struct RendererReport {
    #[serde(default)]
    pub level: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub stack: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub level: Level,
    pub message: String,
    pub stack: Option<String>,
}

static BREAK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("\r\n|[\r\n\u{2028}\u{2029}]").expect("line break"));

/// 보낸 글이 다른 출처의 기록 줄을 꾸미지 못하게 — message 는 한 줄로, stack 은 이어지는 줄마다 표시를 붙인다
pub fn normalize_report(raw: &RendererReport) -> Report {
    let level = if raw.level.as_deref() == Some("warn") {
        Level::Warn
    } else {
        Level::Error
    };
    let message = raw.message.as_deref().map_or_else(
        || "(no message)".to_string(),
        |m| {
            BREAK
                .replace_all(take_chars(m, MAX_REPORT), "\\n")
                .into_owned()
        },
    );
    let stack = raw.stack.as_deref().map(|s| {
        BREAK
            .split(take_chars(s, MAX_REPORT))
            .collect::<Vec<_>>()
            .join("\n  | ")
    });
    Report {
        level,
        message,
        stack,
    }
}

/// 창(window)마다 max 건까지 — 넘은 수는 다음 창이 시작될 때 한 번 알린다
pub struct ReportGate {
    max: u32,
    window: Duration,
    start: Instant,
    count: u32,
    suppressed: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GateAnswer {
    /// 이 보고를 기록한다
    pub take: bool,
    /// 지난 창에서 버린 수 — 있으면 한 줄 남긴다
    pub suppressed: Option<u32>,
}

impl ReportGate {
    pub fn new(max: u32, window: Duration, now: Instant) -> Self {
        Self {
            max,
            window,
            start: now,
            count: 0,
            suppressed: 0,
        }
    }

    pub fn take(&mut self, now: Instant) -> GateAnswer {
        let mut suppressed = None;
        if now.duration_since(self.start) >= self.window {
            self.start = now;
            self.count = 0;
            if self.suppressed > 0 {
                suppressed = Some(self.suppressed);
                self.suppressed = 0;
            }
        }
        self.count += 1;
        let take = self.count <= self.max;
        if !take {
            self.suppressed += 1;
        }
        GateAnswer { take, suppressed }
    }
}
