//! AI 점검 — 최근에 고친 위키 페이지부터 요약을 모아 한 번 묻고, 블록 답을 발견으로 푼다(`ai-lint.ts`).
//! 발견은 승인 탭 검토 항목에도 쌓는다. ui-hangul-ignore: 개발자 주석·AI 프롬프트·AI 답 표식

use std::path::Path;
use std::sync::LazyLock;

use doki_engine::{EngineEvent, FailReason};
use doki_review::items::{NewItem, ReviewItemSource, ReviewItemStore, squash_title};
use doki_wiki::{PageCache, list_wiki};
use regex::Regex;
use serde::Serialize;
use specta::Type;
use unicode_normalization::UnicodeNormalization;

use crate::merge::is_wiki_page_path;

/// 한 번에 점검할 페이지 수 상한 — 232페이지 볼트는 프롬프트가 100KB 를 넘어 모델이 한 번에 못 읽는다.
/// 최근에 고친 페이지부터 이만큼만 본다
pub const LINT_PAGE_LIMIT: usize = 80;

/// 페이지마다 프롬프트에 싣는 앞부분(UTF-16 단위 — 옛 판 `slice(0, 500)`)
const SUMMARY_LIMIT: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum SemanticKind {
    Contradiction,
    Outdated,
    MissingPage,
    Suggestion,
    Duplicate,
}

impl SemanticKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Contradiction => "contradiction",
            Self::Outdated => "outdated",
            Self::MissingPage => "missing-page",
            Self::Suggestion => "suggestion",
            Self::Duplicate => "duplicate",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "contradiction" => Self::Contradiction,
            "outdated" => Self::Outdated,
            "missing-page" => Self::MissingPage,
            "suggestion" => Self::Suggestion,
            "duplicate" => Self::Duplicate,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SemanticFinding {
    pub kind: SemanticKind,
    /// high · medium · low
    pub severity: String,
    pub title: String,
    pub rel: String,
    /// duplicate 만 — 같은 개념을 다루는 두 번째 페이지
    #[serde(skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub rel2: Option<String>,
    pub detail: String,
}

/// 답을 발견으로 풀지 못한 이유 — 문장은 화면 사전이 만든다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum LintUnparsed {
    /// 블록이 닫히지 않았다
    CutOff,
    /// 블록도 "문제 없음" 도 없다
    Unreadable,
    NoVault,
    /// 무거운 작업 칸(점검·합치기 제안)이 차 있다 — 보관함이 달라도 한 번에 하나
    Busy,
    /// 엔진 CLI 를 못 쓴다 — code·detail 은 명령 오류와 같다
    Cli {
        code: String,
        detail: String,
    },
    /// 엔진이 실패했다 — 문장은 엔진 이벤트 사전으로
    Engine {
        reason: FailReason,
        detail: String,
    },
    /// 엔진이 낸 오류 원문
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case", tag = "status")]
pub enum SemanticLintResult {
    Found { findings: Vec<SemanticFinding> },
    Clean,
    Unparsed { reason: LintUnparsed },
}

/// 점검에 싣는 페이지 하나 — 본문은 파일 원문 전부(앞부분만 프롬프트에 싣는다)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LintPage {
    pub rel: String,
    pub title: String,
    pub body: String,
}

/// 최근에 고친 것부터 상한까지 — 방금 위키화한 페이지가 점검에서 빠지지 않게
pub fn lint_pages(cache: &PageCache, vault: &Path) -> std::io::Result<Vec<LintPage>> {
    let mut entries = list_wiki(cache, vault)?;
    entries.sort_by(|a, b| b.mtime_ms.total_cmp(&a.mtime_ms));
    Ok(entries
        .into_iter()
        .take(LINT_PAGE_LIMIT)
        .map(|entry| {
            let body = std::fs::read_to_string(vault.join(&entry.rel)).unwrap_or_default();
            LintPage {
                rel: entry.rel,
                title: entry.title,
                body,
            }
        })
        .collect())
}

/// 앞 `limit` UTF-16 단위 — 짝을 이루는 대리 쌍 중간에서 자르면 그 글자는 뺀다
fn utf16_prefix(text: &str, limit: usize) -> &str {
    let mut units = 0;
    for (at, ch) in text.char_indices() {
        units += ch.len_utf16();
        if units > limit {
            return &text[..at];
        }
    }
    text
}

pub fn lint_prompt(pages: &[LintPage]) -> String {
    let mut lines: Vec<String> = [
        "아래 위키 페이지 요약을 점검해 모순·오래된 내용·누락된 페이지·개선 제안·같은 개념을 다루는 두 페이지를 찾아라.",
        "답은 반드시 다음 블록 형식으로만 하라. 블록 밖 산문은 해석에서 버린다.",
        "",
        "---LINT: <contradiction|outdated|missing-page|suggestion|duplicate>|<high|medium|low>|<제목>|<wiki/ 페이지 경로>---",
        "<한 줄 설명>",
        "---END LINT---",
        "",
        "duplicate 는 경로 칸에 두 페이지를 `wiki/a.md + wiki/b.md` 처럼 적어라.",
        "",
        "결함을 찾지 못했으면 블록 없이 \"문제 없음\"이라고만 답하라.",
        "",
    ]
    .iter()
    .map(|line| (*line).to_string())
    .collect();
    lines.extend(pages.iter().map(|page| {
        format!(
            "## {} — {}\n{}",
            page.rel,
            page.title,
            utf16_prefix(&page.body, SUMMARY_LIMIT)
        )
    }));
    lines.join("\n")
}

static BLOCK_START: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^---LINT:\s*([^|\n]+)\|([^|\n]+)\|([^|\n]*)\|([^|\n]*)---\s*$")
        .expect("lint block start")
});
static BLOCK_END: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^---END LINT---\s*$").expect("lint block end"));

/// duplicate 의 경로 칸 — `wiki/a.md + wiki/b.md`. 위키 안의 서로 다른 두 페이지여야 합치기를 제안할 수 있다
fn duplicate_pair(rel: &str) -> Option<(String, String)> {
    let parts: Vec<&str> = rel.split('+').map(str::trim).collect();
    let fold = |part: &str| part.nfc().collect::<String>().to_lowercase();
    // 대소문자만 다른 두 경로는 macOS·Windows 기본 디스크에서 한 파일이다
    let [a, b] = parts.as_slice() else {
        return None;
    };
    if fold(a) == fold(b) || !is_wiki_page_path(a) || !is_wiki_page_path(b) {
        return None;
    }
    Some(((*a).to_string(), (*b).to_string()))
}

struct Open {
    kind: String,
    severity: String,
    title: String,
    rel: String,
    detail: Vec<String>,
}

pub fn parse_semantic_lint(text: &str, existing_titles: &[String]) -> SemanticLintResult {
    let known: Vec<String> = existing_titles.iter().map(|t| squash_title(t)).collect();
    let mut findings = Vec::new();
    let mut current: Option<Open> = None;
    for line in text.split('\n') {
        let Some(open) = current.as_mut() else {
            if let Some(caps) = BLOCK_START.captures(line) {
                let cap = |i: usize| caps.get(i).map_or("", |m| m.as_str()).trim().to_string();
                current = Some(Open {
                    kind: cap(1),
                    severity: cap(2),
                    title: cap(3),
                    rel: cap(4),
                    detail: Vec::new(),
                });
            }
            continue;
        };
        if !BLOCK_END.is_match(line) {
            open.detail.push(line.to_string());
            continue;
        }
        let Some(open) = current.take() else {
            continue;
        };
        let kind = SemanticKind::parse(&open.kind);
        let severity_ok = matches!(open.severity.as_str(), "high" | "medium" | "low");
        let known_title =
            kind == Some(SemanticKind::MissingPage) && known.contains(&squash_title(&open.title));
        let pair = if kind == Some(SemanticKind::Duplicate) {
            let pair = duplicate_pair(&open.rel);
            if pair.is_none() {
                eprintln!(
                    "[doki] dropped AI check duplicate finding — paths are not two wiki pages: {} {}",
                    open.title, open.rel
                );
                continue;
            }
            pair
        } else {
            None
        };
        let Some(kind) = kind else {
            continue;
        };
        if !severity_ok || known_title {
            continue;
        }
        let (rel, rel2) = match pair {
            Some((a, b)) => (a, Some(b)),
            None => (open.rel, None),
        };
        findings.push(SemanticFinding {
            kind,
            severity: open.severity,
            title: open.title,
            rel,
            rel2,
            detail: open.detail.join("\n").trim().to_string(),
        });
    }
    if current.is_some() {
        return SemanticLintResult::Unparsed {
            reason: LintUnparsed::CutOff,
        };
    }
    if !findings.is_empty() {
        return SemanticLintResult::Found { findings };
    }
    // 프롬프트가 시킨 AI 답 표식
    if text.contains("문제 없음") {
        return SemanticLintResult::Clean;
    }
    SemanticLintResult::Unparsed {
        reason: LintUnparsed::Unreadable,
    }
}

/// 점검 실행의 이벤트를 모은다 — 글은 줄바꿈으로 잇고, 엔진 실패는 그 자리에서 결과가 된다
#[derive(Debug, Default)]
pub struct LintAnswer {
    text: String,
    failed: Option<LintUnparsed>,
}

impl LintAnswer {
    pub fn push(&mut self, event: &EngineEvent) {
        if self.failed.is_some() {
            return;
        }
        match event {
            EngineEvent::Text { text } => {
                if !self.text.is_empty() {
                    self.text.push('\n');
                }
                self.text.push_str(text);
            }
            EngineEvent::Error { message } => {
                self.failed = Some(LintUnparsed::Error {
                    message: message.clone(),
                });
            }
            EngineEvent::Fail { reason, detail } => {
                self.failed = Some(LintUnparsed::Engine {
                    reason: *reason,
                    detail: detail.clone(),
                });
            }
            _ => {}
        }
    }

    pub fn finish(self, existing_titles: &[String]) -> SemanticLintResult {
        match self.failed {
            Some(reason) => SemanticLintResult::Unparsed { reason },
            None => parse_semantic_lint(&self.text, existing_titles),
        }
    }
}

/// 새 답 모으개 — 이름은 옛 판 서비스의 run 루프 자리
pub fn collect_lint_answer() -> LintAnswer {
    LintAnswer::default()
}

/// 발견을 검토 항목으로 남긴다 — 기록이 실패해도 점검 결과는 그대로 돌려준다. 무시한 발견은 저장소가 거른다
pub fn record_lint_result(store: &ReviewItemStore, vault: &Path, result: &SemanticLintResult) {
    let SemanticLintResult::Found { findings } = result else {
        return;
    };
    let items = findings
        .iter()
        .map(|f| NewItem {
            source: ReviewItemSource::AiLint,
            kind: f.kind.name().to_string(),
            title: f.title.clone(),
            detail: f.detail.clone(),
            rel: (!f.rel.is_empty()).then(|| f.rel.clone()),
        })
        .collect();
    if let Err(err) = store.add(vault, items) {
        eprintln!("[doki] review item record failed (ai-lint): {err}");
    }
}
