//! 체크박스 수 — 트리 진행 고리(Electron 판 `shared/wiki/checkbox.ts` 의 `countCheckboxes`·`WikiService.checkboxCounts`).
//! 코드 블록 안의 줄은 세지 않는다 — 계획 문서에는 명령·YAML 예시가 같이 살고, 그 안의 글자를 세면 진행률이 거짓말을 한다.
//! ui-hangul-ignore: 개발자 주석

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use specta::Type;

/// 체크박스는 목록 항목의 머리에만 있다. `]` 뒤에 공백과 글이 와야 한다 — 리더(remark-gfm)는
/// 빈 `- [ ]` 을 체크박스로 그리지 않으므로 세지도 않는다(렌더러 `shared/wiki/checkbox.ts` 와 같다)
static CHECKBOX_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:[-*+]|\d+[.)])\s+\[([ xX])\][ \t]+\S").expect("checkbox pattern")
});
static FENCE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(```|~~~)").expect("fence pattern"));

/// 한 번에 세는 파일 수 상한 — 렌더러도 이만큼씩 나눠 묻는다. 갈라지면 잘린 나머지가 "체크박스 없음" 으로 굳는다
pub const CHECKBOX_BATCH: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
pub struct CheckboxCount {
    pub done: u32,
    pub total: u32,
}

/// 그 문서의 체크박스 n/m — 체크박스가 없으면 둘 다 0. 울타리는 연 문자(``` 또는 ~~~)가 같아야 닫힌다
pub fn count_checkboxes(markdown: &str) -> CheckboxCount {
    let mut count = CheckboxCount { done: 0, total: 0 };
    let mut fence: Option<String> = None;
    for line in markdown.split('\n') {
        let mark = FENCE_RE.captures(line).map(|c| c[1].to_string());
        if let Some(open) = &fence {
            if mark.as_deref() == Some(open) {
                fence = None;
            }
            continue;
        }
        if mark.is_some() {
            fence = mark;
            continue;
        }
        if let Some(caps) = CHECKBOX_RE.captures(line) {
            count.total += 1;
            if &caps[1] != " " {
                count.done += 1;
            }
        }
    }
    count
}

/// 파일 트리의 진행 고리 — 펼친 폴더의 md 를 한 번에 세어 준다. 체크박스가 없는 문서는 빼고 돌려준다.
/// 앞의 [`CHECKBOX_BATCH`] 개만 센다. 보관함 밖·숨김·md 가 아닌 것·못 읽는 파일은 그 행만 빠진다
pub fn checkbox_counts(vault: &Path, rels: &[String]) -> HashMap<String, CheckboxCount> {
    let mut counts = HashMap::new();
    for rel in rels.iter().take(CHECKBOX_BATCH) {
        let Some(full) = doki_vault::resolve_in_vault(vault, rel) else {
            continue;
        };
        // 해석된 경로로 판정한다 — `wiki/../x.md` 우회 차단
        let Ok(inside) = full.strip_prefix(vault) else {
            continue;
        };
        let normalized = inside
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        if !doki_vault::is_vault_file(&normalized) || !normalized.to_lowercase().ends_with(".md") {
            continue;
        }
        let Ok(bytes) = fs::read(&full) else {
            continue;
        };
        let count = count_checkboxes(&String::from_utf8_lossy(&bytes));
        if count.total > 0 {
            counts.insert(rel.clone(), count);
        }
    }
    counts
}
