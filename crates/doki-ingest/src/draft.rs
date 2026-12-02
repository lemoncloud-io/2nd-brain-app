//! 위키 초안 호출 — 프롬프트 조립과 출력 파서(Electron 판 `draft-prompt.ts`). AI 는 본문 초안만 낸다.
//! 파일 쓰기·속성 완성(INDEX·run-log 포함)은 [`crate::assemble`] 이 코드로 한다.
//! 출력 계약: `@@ wiki/<slug>.md` 로 시작하는 펜스 블록. 어기면 재시도 사유(AI 에게 보내는 말)로 돌려준다.
//! ui-hangul-ignore: AI 프롬프트·AI 에게 보내는 재시도 사유

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::{utf16_len, utf16_prefix};

pub const PAGE_TYPES: [&str; 4] = ["concept", "tool", "model", "framework"];
pub const PAGE_STATUS: [&str; 4] = ["stub", "draft", "complete", "needs-update"];
/// 방향성 문서 상한(UTF-16) — 길면 자르고 잘림 표시를 붙인다
pub const PURPOSE_MAX_CHARS: usize = 2000;

static SLUG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9-]*$").expect("slug pattern"));
static REL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^wiki/[a-z0-9][a-z0-9-]*\.md$").expect("rel pattern"));
static BLOCK_SPLIT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^@@\s+").expect("block pattern"));
static H1_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^#\s+(.+)\s*$").expect("h1"));
static TOPICS_LINE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^topics:(.*)$").expect("topics line"));
static SOURCE_HEADER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^## SOURCE (\d+):\s*(.+?)\s*$").expect("source header"));
static AT_WIKI_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"@@\s+wiki/").expect("at wiki"));

/// 관련·갱신 대상 문서 — 프롬프트에 전문으로 싣는다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileText {
    pub rel: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelatedText {
    pub rel: String,
    pub title: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftInput {
    pub title: String,
    pub source: Option<String>,
    pub body: String,
    /// 기존 노트 갱신이면 그 전문 — 같은 경로로 덮어쓴다
    pub update_targets: Vec<FileText>,
    /// 관련 노트 전문 — 이 안에 없는 경로로 UPDATE 를 내면 탈락한다
    pub bodies: Vec<RelatedText>,
    /// wiki/topics/ 기존 slug
    pub topics: Vec<String>,
    /// 볼트의 wiki-concept 템플릿 전문
    pub template: String,
    /// purpose.md 전문 — 없으면 빈 문자열
    pub purpose: String,
}

fn purpose_block(purpose: &str) -> String {
    if purpose.is_empty() {
        return String::new();
    }
    let clipped = if utf16_len(purpose) > PURPOSE_MAX_CHARS {
        format!("{}\n…(이하 잘림)", utf16_prefix(purpose, PURPOSE_MAX_CHARS))
    } else {
        purpose.to_string()
    };
    [
        "Wiki purpose (direction — prefer topics and questions in scope):",
        &clipped,
        "",
    ]
    .join("\n")
}

fn source_line(title: &str, source: Option<&str>) -> String {
    match source {
        Some(s) => format!("{title} ({s})"),
        None => title.to_string(),
    }
}

fn file_blocks(targets: &[FileText]) -> impl Iterator<Item = String> + '_ {
    targets
        .iter()
        .map(|t| format!("--- FILE {} ---\n{}", t.rel, t.content))
}

fn related_blocks(bodies: &[RelatedText]) -> impl Iterator<Item = String> + '_ {
    bodies
        .iter()
        .map(|t| format!("--- FILE {} ({}) ---\n{}", t.rel, t.title, t.content))
}

const OUTPUT_BLOCK: [&str; 9] = [
    "```",
    "@@ wiki/<english-kebab-slug>.md",
    "---",
    "type: <one of the four>",
    "topics: [<slug>, ...]",
    "status: <stub|draft>",
    "---",
    "# <Korean title>",
    "<body sections>",
];

pub fn build_draft_prompt(input: &DraftInput) -> String {
    let updating = if input.update_targets.is_empty() {
        "Create new wiki notes. Split into multiple notes only if the source holds truly separate concepts.".to_string()
    } else {
        let mut lines = vec![
            "This source was clipped before. UPDATE these existing notes instead of creating duplicates.".to_string(),
            "Rewrite each target file fully, integrating the new material. Keep its path.".to_string(),
        ];
        lines.extend(file_blocks(&input.update_targets));
        lines.join("\n")
    };
    let linking = if input.bodies.is_empty() {
        String::new()
    } else {
        let mut lines = vec![
            "Related notes (full text below) — mention their concept with [[slug|Alias]] links where the draft touches them.".to_string(),
            "If the source belongs inside one of these, output an UPDATE block for its path with the full rewritten file instead of a new page.".to_string(),
            "UPDATE blocks are accepted ONLY for paths listed under --- FILE below; any other path is dropped.".to_string(),
        ];
        lines.extend(related_blocks(&input.bodies));
        lines.join("\n")
    };
    let mut out: Vec<String> = vec![
        "You are drafting wiki article(s) for an Obsidian markdown knowledge vault.".into(),
        "Rules:".into(),
        "- Body prose in Korean. Section headings in English: Summary, Details, Connections, Open Questions.".into(),
        format!("- type must be one of: {}.", PAGE_TYPES.join(", ")),
        format!(
            "- topics: reuse from [{}] when one fits; otherwise propose a new English kebab-case slug.",
            input.topics.join(", ")
        ),
        "- status: stub if under 350 words, otherwise draft.".into(),
        "- Do NOT write sources/created/updated frontmatter — the app fills those.".into(),
        "- Do NOT write INDEX, TOPIC_MAP, topic pages, or run-logs — the app updates those.".into(),
        "- No tools needed; all context is in this prompt. Output ONLY the fenced blocks below.".into(),
        String::new(),
        "Template to follow:".into(),
        input.template.clone(),
        String::new(),
        purpose_block(&input.purpose),
        format!("Source: {}", source_line(&input.title, input.source.as_deref())),
        input.body.clone(),
        String::new(),
        updating,
        String::new(),
        linking,
        String::new(),
        "Output contract (nothing else):".into(),
    ];
    out.extend(OUTPUT_BLOCK.iter().map(|s| (*s).to_string()));
    out.push("```".into());
    out.join("\n")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftPage {
    pub rel: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub topics: Vec<String>,
    pub status: String,
    pub title: String,
    pub body: String,
}

fn title_of(body: &str) -> Option<String> {
    body.split('\n')
        .find_map(|line| H1_RE.captures(line).map(|c| c[1].trim().to_string()))
}

/// 앞뒤 따옴표 하나씩 — 옛 판 `replace(/^["']|["']$/g, '')`
fn unquote(s: &str) -> &str {
    let s = s.strip_prefix(['"', '\'']).unwrap_or(s);
    s.strip_suffix(['"', '\'']).unwrap_or(s)
}

fn field(fm: &str, key: &str) -> String {
    let re = Regex::new(&format!(r"(?m)^{key}:(.*)$")).expect("field pattern");
    let raw = re
        .captures(fm)
        .map(|c| c[1].trim().to_string())
        .unwrap_or_default();
    unquote(&raw).to_string()
}

/// 출력 계약이 블록을 코드 펜스로 감싸 보여 줘서 AI 가 닫는 펜스까지 따라 쓴다 — 블록 끝의 짝 없는 펜스 줄은
/// 본문이 아니다(위키 페이지 끝에 `\`\`\`` 한 줄이 남았다, 2026-12-02)
fn strip_closing_fence(block: &str) -> &str {
    let fences = block
        .lines()
        .filter(|l| l.trim_start().starts_with("```"))
        .count();
    if fences % 2 == 0 {
        return block;
    }
    match block.rfind('\n') {
        Some(cut) if block[cut + 1..].trim().starts_with("```") => block[..cut].trim_end(),
        _ => block,
    }
}

/// `@@ ` 블록을 [`DraftPage`] 로 — 계약 위반은 Err(재시도 사유)
pub fn parse_draft(output: &str) -> Result<Vec<DraftPage>, String> {
    let blocks: Vec<&str> = BLOCK_SPLIT_RE
        .split(output)
        .map(|b| strip_closing_fence(b.trim()))
        .filter(|b| !b.is_empty() && !b.starts_with("```"))
        .collect();
    if blocks.is_empty() {
        return Err("출력에 `@@ wiki/...` 블록이 없어요".into());
    }
    let mut pages = Vec::new();
    for block in blocks {
        let (rel, text) = match block.find('\n') {
            Some(nl) => (block[..nl].trim(), &block[nl + 1..]),
            None => (block.trim(), ""),
        };
        if !REL_RE.is_match(rel) {
            return Err(format!("경로가 wiki 케밥 규칙이 아니에요: {rel}"));
        }
        if let Some(first) = doki_verify::scan_frontmatter(text, rel).first() {
            return Err(format!("frontmatter 구조가 깨졌어요 ({rel}): {first}"));
        }
        let fm = text
            .strip_prefix("---\n")
            .and_then(|rest| rest.find("\n---").map(|close| &rest[..close]))
            .unwrap_or("");
        let kind = field(fm, "type");
        if !PAGE_TYPES.contains(&kind.as_str()) {
            let shown = if kind.is_empty() { "(없음)" } else { &kind };
            return Err(format!("type 이 목록에 없어요 ({rel}): {shown}"));
        }
        let topics_raw = TOPICS_LINE_RE
            .captures(fm)
            .map(|c| c[1].trim().to_string())
            .unwrap_or_default();
        let topics_raw = topics_raw.strip_prefix('[').unwrap_or(&topics_raw);
        let topics_raw = topics_raw.strip_suffix(']').unwrap_or(topics_raw);
        let topics: Vec<String> = topics_raw
            .split(',')
            .map(|t| unquote(t.trim()).to_string())
            .filter(|t| !t.is_empty())
            .collect();
        if let Some(bad) = topics.iter().find(|t| !SLUG_RE.is_match(t)) {
            return Err(format!("topics slug 가 케밥이 아니에요 ({rel}): {bad}"));
        }
        let status = field(fm, "status");
        if !PAGE_STATUS.contains(&status.as_str()) {
            let shown = if status.is_empty() {
                "(없음)"
            } else {
                &status
            };
            return Err(format!("status 가 목록에 없어요 ({rel}): {shown}"));
        }
        let Some(title) = title_of(text) else {
            return Err(format!("H1 제목이 없어요 ({rel})"));
        };
        pages.push(DraftPage {
            rel: rel.to_string(),
            kind,
            topics,
            status,
            title,
            body: text.to_string(),
        });
    }
    for (i, page) in pages.iter().enumerate() {
        if pages[..i].iter().any(|p| p.rel == page.rel) {
            return Err(format!("같은 경로가 두 번 나왔어요: {}", page.rel));
        }
    }
    Ok(pages)
}

/// 묶음 초안의 소스 하나
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchSource {
    pub raw_name: String,
    pub title: String,
    pub source: Option<String>,
    pub body: String,
    pub update_targets: Vec<FileText>,
    pub bodies: Vec<RelatedText>,
}

pub fn build_batch_draft_prompt(
    sources: &[BatchSource],
    topics: &[String],
    template: &str,
    purpose: &str,
) -> String {
    let sections = sources
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let n = i + 1;
            let updating = if s.update_targets.is_empty() {
                format!("Create new wiki notes for source {n}. Split into multiple notes only if this source holds truly separate concepts.")
            } else {
                let mut lines = vec![
                    format!("This source was clipped before. UPDATE these existing notes instead of creating duplicates (source {n} only)."),
                    "Rewrite each target file fully, integrating the new material. Keep its path.".to_string(),
                ];
                lines.extend(file_blocks(&s.update_targets));
                lines.join("\n")
            };
            let linking = if s.bodies.is_empty() {
                String::new()
            } else {
                let mut lines = vec![
                    format!("Related notes for source {n} (full text below) — mention their concept with [[slug|Alias]] links where the draft touches them."),
                    format!("If source {n} belongs inside one of these, output an UPDATE block for its path with the full rewritten file instead of a new page."),
                    format!("UPDATE blocks for source {n} are accepted ONLY for paths listed under its --- FILE below; any other path is dropped."),
                ];
                lines.extend(related_blocks(&s.bodies));
                lines.join("\n")
            };
            [
                format!("## SOURCE {n}: raw/{}", s.raw_name),
                format!("Title: {}", source_line(&s.title, s.source.as_deref())),
                s.body.clone(),
                String::new(),
                updating,
                String::new(),
                linking,
            ]
            .join("\n")
        })
        .collect::<Vec<_>>()
        .join("\n\n---\n\n");
    let mut out: Vec<String> = vec![
        "You are drafting wiki article(s) for an Obsidian markdown knowledge vault.".into(),
        format!("You receive {} independent sources. Draft EACH source independently.", sources.len()),
        "Rules:".into(),
        "- Body prose in Korean. Section headings in English: Summary, Details, Connections, Open Questions.".into(),
        format!("- type must be one of: {}.", PAGE_TYPES.join(", ")),
        format!(
            "- topics: reuse from [{}] when one fits; otherwise propose a new English kebab-case slug.",
            topics.join(", ")
        ),
        "- status: stub if under 350 words, otherwise draft.".into(),
        "- Do NOT write sources/created/updated frontmatter — the app fills those.".into(),
        "- Do NOT write INDEX, TOPIC_MAP, topic pages, or run-logs — the app updates those.".into(),
        "- Do NOT mix concepts across sources. A page for source N must use only source N material (plus its related notes).".into(),
        "- No tools needed; all context is in this prompt. Output ONLY the sections below.".into(),
        String::new(),
        "Template to follow (applies to every page):".into(),
        template.to_string(),
        String::new(),
        purpose_block(purpose),
        sections,
        String::new(),
        "Output contract (nothing else). One section per source, in order:".into(),
        "## SOURCE <n>: raw/<file>".into(),
    ];
    out.extend(OUTPUT_BLOCK.iter().map(|s| (*s).to_string()));
    out.push("```".into());
    out.push("- Repeat the @@ block(s) under the matching SOURCE section.".into());
    out.push(
        "- A source with genuinely nothing new may have an empty section (header only).".into(),
    );
    out.push("- Never emit the same wiki path under two different SOURCE sections.".into());
    out.join("\n")
}

/// 묶음 출력을 소스별 섹션으로 — 헤더 누락·중복·개수 어긋남은 Err
pub fn split_batch_sections(output: &str, expected: usize) -> Result<Vec<String>, String> {
    let found: Vec<(u64, usize)> = SOURCE_HEADER_RE
        .captures_iter(output)
        .map(|c| {
            let index = c[1].parse::<u64>().unwrap_or(u64::MAX);
            (index, c.get(0).map_or(0, |m| m.start()))
        })
        .collect();
    if found.is_empty() {
        return Err("출력에 `## SOURCE n` 섹션이 없어요".into());
    }
    for (i, (index, _)) in found.iter().enumerate() {
        if found[..i].iter().any(|(v, _)| v == index) {
            return Err(format!("SOURCE 섹션이 두 번 나왔어요: {index}"));
        }
    }
    for n in 1..=expected as u64 {
        if !found.iter().any(|(v, _)| *v == n) {
            return Err(format!("SOURCE 섹션이 빠졌어요: {n}"));
        }
    }
    if found.len() != expected {
        return Err(format!(
            "SOURCE 섹션이 {expected}개가 아니에요: {}개",
            found.len()
        ));
    }
    let mut ordered = found;
    ordered.sort_by_key(|(index, _)| *index);
    let sections = ordered
        .iter()
        .enumerate()
        .map(|(i, (_, start))| {
            let end = ordered.get(i + 1).map_or(output.len(), |(_, s)| *s);
            let from = output[*start..]
                .find('\n')
                .map_or(output.len(), |nl| start + nl + 1);
            output[from.min(end)..end].trim().to_string()
        })
        .collect();
    Ok(sections)
}

/// 묶음 출력 파서 — 섹션마다 [`parse_draft`]. 빈 섹션은 0페이지, 소스 사이 같은 경로는 전체 실패(낱개 폴백)
pub fn parse_batch_draft(output: &str, expected: usize) -> Result<Vec<Vec<DraftPage>>, String> {
    let sections = split_batch_sections(output, expected)?;
    let mut per_source = Vec::new();
    for section in &sections {
        if section.is_empty() {
            per_source.push(Vec::new());
            continue;
        }
        match parse_draft(section) {
            Ok(pages) => per_source.push(pages),
            // @@ 블록 없는 섹션(모델이 "쓸 것 없음"을 빈칸으로 낸 경우) — 0페이지
            Err(reason) if reason.contains("`@@ wiki") && !AT_WIKI_RE.is_match(section) => {
                per_source.push(Vec::new());
            }
            Err(reason) => return Err(reason),
        }
    }
    let mut seen: Vec<(&str, usize)> = Vec::new();
    for (i, pages) in per_source.iter().enumerate() {
        for page in pages {
            if let Some((_, prev)) = seen.iter().find(|(rel, _)| *rel == page.rel) {
                return Err(format!(
                    "같은 경로가 다른 소스에 두 번 나왔어요: {} (SOURCE {}, {})",
                    page.rel,
                    prev + 1,
                    i + 1
                ));
            }
            seen.push((&page.rel, i));
        }
    }
    Ok(per_source)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_closing_fence_the_ai_copies_from_the_contract_is_not_body() {
        let out = "```\n@@ wiki/a.md\n---\ntype: concept\ntopics: [x]\nstatus: stub\n---\n# 가\n\n## Summary\n\n```sh\nls\n```\n\n본문\n```\n";
        let pages = parse_draft(out).unwrap();
        assert!(
            pages[0].body.trim_end().ends_with("본문"),
            "{}",
            pages[0].body
        );
        assert!(pages[0].body.contains("```sh\nls\n```"), "inner code stays");
    }
}
