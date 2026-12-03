//! 구조 점검 — 끊긴 링크·들어오는 링크 없음·나가는 링크 없음(Electron 판 `src/shared/wiki/lint.ts`).
//! 문구는 화면이 사전으로 만든다. ui-hangul-ignore: 개발자 주석 · 고르기 사본 이름 규칙(볼트 데이터)

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use specta::Type;

use crate::parse::{LinkResolver, PageRef, WikiPage};

/// 들어오는 링크 면제 — 진입점·시스템 페이지
pub const LINT_EXEMPT: &[&str] = &["wiki/INDEX.md", "wiki/TOPIC_MAP.md", "wiki/VAULT_MEMORY.md"];

/// 고르기에서 안 고른 쪽을 남겨 둔 사본 — 링크가 없는 게 정상이다
static KEPT_ASIDE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"-충돌-(내것|팀것)-\d{4}-\d{2}-\d{2}(-\d+)?\.md$").expect("kept-aside pattern")
});

fn exempt(rel: &str) -> bool {
    LINT_EXEMPT.contains(&rel) || KEPT_ASIDE.is_match(rel)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum LintFinding {
    Orphan {
        rel: String,
    },
    BrokenLink {
        rel: String,
        line: u32,
        target: String,
    },
    NoOutlinks {
        rel: String,
    },
}

pub fn lint_structure(pages: &[WikiPage]) -> Vec<LintFinding> {
    let index: Vec<PageRef> = pages
        .iter()
        .map(|p| PageRef {
            rel: p.rel.clone(),
            slug: p.slug.clone(),
        })
        .collect();
    let resolver = LinkResolver::new(&index);
    let mut findings = Vec::new();
    for page in pages {
        for link in &page.links {
            // 빈 `[[ ]]` 은 못 찾음과 같은 취급 — 볼트 파일로 이어진 링크는 볼트 규칙상 정상
            if link.target.is_empty() {
                continue;
            }
            if link.vault_file != Some(true) && resolver.resolve(&link.target).is_none() {
                findings.push(LintFinding::BrokenLink {
                    rel: page.rel.clone(),
                    line: link.line.unwrap_or(1),
                    target: link.target.clone(),
                });
            }
        }
    }
    // 면제 페이지로의 링크도 유효한 들어오는 링크다(면제는 들어오는 링크 판정에서만)
    let mut incoming: HashMap<&str, u32> = HashMap::new();
    for page in pages {
        for link in &page.links {
            if let Some(rel) = resolver.resolve(&link.target) {
                *incoming.entry(rel).or_default() += 1;
            }
        }
    }
    for page in pages {
        if !exempt(&page.rel) && incoming.get(page.rel.as_str()).copied().unwrap_or(0) == 0 {
            findings.push(LintFinding::Orphan {
                rel: page.rel.clone(),
            });
        }
        if !exempt(&page.rel) && page.links.is_empty() {
            findings.push(LintFinding::NoOutlinks {
                rel: page.rel.clone(),
            });
        }
    }
    findings
}
