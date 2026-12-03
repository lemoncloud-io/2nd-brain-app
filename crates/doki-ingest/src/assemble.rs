//! 위키화 조립(결정론, Electron 판 `assemble.ts`) — AI 초안을 볼트에 쓴다. 판단이 필요 없는 일만 한다:
//! 페이지 쓰기·기존 노트 링크·토픽 페이지·INDEX·TOPIC_MAP·run-log·결과 커밋. 본문에는 손대지 않는다.
//! ui-hangul-ignore: 볼트에 남는 run-log·탈락 사유 문구

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::LazyLock;
use std::time::Instant;

use doki_git::Git;
use doki_wiki::{
    MentionDoc, PageCache, frontmatter_length, link_mention, list_docs, mention_terms,
    unlinked_mentions,
};
use regex::Regex;
use yaml_rust2::Yaml;

use crate::draft::DraftPage;
use crate::prepare::{PreparedClipping, frontmatter_yaml};
use crate::{Fallible, read_rel};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageKind {
    Created,
    Updated,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssembledPage {
    pub rel: String,
    pub kind: PageKind,
    pub title: String,
    pub topics: Vec<String>,
}

/// 클리핑 하나의 초안 — `updatable` 은 덮어써도 되는 기존 경로
#[derive(Debug, Clone)]
pub struct Draft {
    pub clipping: PreparedClipping,
    pub pages: Vec<DraftPage>,
    pub updatable: Vec<String>,
}

/// 구간 계측 — 파이프라인이 재고 run-log 에 적는다(ms·UTF-16 문자·호출 횟수)
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IngestMeasure {
    pub prompt_chars: u64,
    pub draft_calls: u32,
    pub prepare_ms: u64,
    pub draft_ms: u64,
    pub assemble_ms: u64,
}

pub struct AssembleInput<'a> {
    pub vault: &'a Path,
    pub date: &'a str,
    pub author_slug: &'a str,
    pub drafts: &'a [Draft],
    pub measure: Option<IngestMeasure>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssembleResult {
    pub pages: Vec<AssembledPage>,
    pub skipped: Vec<(String, String)>,
    pub topics: Vec<String>,
    pub run_log_rel: String,
}

/// ms → "28.6초"
fn sec(ms: u64) -> String {
    format!("{:.1}초", ms as f64 / 1000.0)
}

/// 12345 → "12,345"(ko-KR 자릿수 묶음)
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn write_rel(vault: &Path, rel: &str, text: &str) -> Fallible<()> {
    let path = vault.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, text)?;
    Ok(())
}

/// 멀티바이트를 자르지 않는 바이트 상한
fn cut_bytes(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn body_of_page(page: &DraftPage) -> &str {
    crate::prepare::body_of(&page.body)
}

/// 옛 판 `String(x)` — YAML 값을 글로
fn yaml_text(value: &Yaml) -> String {
    match value {
        Yaml::String(s) | Yaml::Real(s) => s.clone(),
        Yaml::Integer(i) => i.to_string(),
        Yaml::Boolean(b) => b.to_string(),
        Yaml::Array(items) => items.iter().map(yaml_text).collect::<Vec<_>>().join(","),
        Yaml::Hash(_) => "[object Object]".into(),
        _ => "null".into(),
    }
}

/// 기존 sources — YAML 로 읽는다(정규식으로는 들여쓰기 변형을 놓쳐 출처를 날린다)
fn existing_sources(vault: &Path, rel: &str) -> Vec<String> {
    let Some(text) = read_rel(vault, rel) else {
        return Vec::new();
    };
    let Some(Yaml::Hash(map)) = frontmatter_yaml(&text) else {
        return Vec::new();
    };
    match map.get(&Yaml::String("sources".into())) {
        Some(Yaml::Array(items)) => items.iter().map(yaml_text).collect(),
        _ => Vec::new(),
    }
}

static CREATED_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?m)^created:\s*["']?(.*?)["']?\s*$"#).expect("created pattern")
});

fn existing_created(vault: &Path, rel: &str, date: &str) -> String {
    let text = read_rel(vault, rel).unwrap_or_default();
    let value = CREATED_RE
        .captures(&text)
        .map(|c| c[1].trim().to_string())
        .unwrap_or_default();
    if value.is_empty() || value == "{{date}}" {
        date.to_string()
    } else {
        value
    }
}

fn frontmatter(
    kind: &str,
    topics: &[String],
    status: &str,
    sources: &[String],
    created: &str,
    updated: &str,
) -> String {
    let mut lines = vec![
        "---".to_string(),
        format!("type: {kind}"),
        format!("topics: [{}]", topics.join(", ")),
        format!("status: {status}"),
        "sources:".to_string(),
    ];
    lines.extend(sources.iter().map(|s| format!("  - \"{s}\"")));
    lines.push(format!("created: \"{created}\""));
    lines.push(format!("updated: \"{updated}\""));
    lines.push("---".to_string());
    lines.join("\n")
}

/// 따옴표 칸에 넣는 제목 — `"` 는 YAML 을 깨서 `'` 로
fn quote_title(title: &str) -> String {
    title.replace('"', "'")
}

/// 본문 목록 줄 — 템플릿 꼴 `- [[wiki/<대상>|제목]]`(doki 템플릿 INDEX·TOPIC_MAP·주제 페이지가 이렇게 적는다).
/// 따옴표 친 위키링크는 frontmatter 표기다(VAULT_RULES § Frontmatter links) — 본문은 맨 `[[…]]`
fn link_line(target: &str, title: &str) -> String {
    format!("- [[wiki/{target}|{}]]", quote_title(title))
}

static PLACEHOLDER_RE: LazyLock<Regex> = LazyLock::new(|| {
    // 빈 글머리 `-` 한 줄 — 옛 판이 새 토픽 페이지에 남긴 자리
    Regex::new(r"_No (topics|compiled wiki articles) yet\._|(?m:^-[ \t]*$)").expect("placeholder")
});
static HEADING2_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^##\s").expect("h2"));
// 옛 판이 본문 목록에 쓴 따옴표 링크 줄 — `- "[[topics/x|x]]"` 는 화면에 따옴표째 보인다
static QUOTED_LINK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^(\s*-\s+)"(\[\[[^\]\n]+\]\])"\s*$"#).expect("quoted link"));
// 목록 줄이 가리키는 대상 — `wiki/` 접두는 템플릿 표기라 같은 대상으로 본다
static LIST_LINK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*-\s+\[\[(?:wiki/)?([^\]|#\n]+)").expect("list link"));

/// 목록 절을 고치는 김에 옛 줄을 정리한다 — 따옴표 링크는 맨 `[[…]]` 로 펴고, 같은 대상을 가리키는 목록 줄은
/// 첫 줄만 남긴다(옛 판 줄과 새 판 줄이 같은 주제를 두 번 보였다, 2026-12-01)
fn tidy_link_lines(section: &str) -> String {
    let mut seen = HashSet::new();
    section
        .split('\n')
        .filter_map(|line| {
            let line = QUOTED_LINK_RE.replace(line, "$1$2");
            let repeated = LIST_LINK_RE
                .captures(&line)
                .is_some_and(|c| !seen.insert(c[1].trim().to_string()));
            (!repeated).then(|| line.into_owned())
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn trim_end_newlines(s: &str) -> &str {
    s.trim_end_matches('\n')
}

/// 목록 섹션에 링크 추가 — 자리표시면 바꾸고, 이미 있으면 그대로
fn append_link(text: &str, section: &str, line: &str, slug: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let Some(head) = lines.iter().position(|l| l.trim() == section) else {
        return format!("{}\n\n{section}\n\n{line}\n", trim_end_newlines(text));
    };
    let end = (head + 1..lines.len())
        .find(|&i| HEADING2_RE.is_match(lines[i].trim()))
        .unwrap_or(lines.len());
    let section_text = tidy_link_lines(&lines[head + 1..end].join("\n"));
    // `[[herdr` 가 `[[herdr-x` 에 걸리지 않게 경계까지 본다. doki 템플릿은 `[[wiki/topics/x|…]]` 로 적는다
    let present = Regex::new(&format!(
        r"\[\[(?:wiki/)?{}(?:\]\]|[|#])",
        regex::escape(slug)
    ))
    .is_ok_and(|re| re.is_match(&section_text));
    let body = if present {
        section_text
    } else if PLACEHOLDER_RE.is_match(&section_text) {
        PLACEHOLDER_RE
            .replace(&section_text, regex::NoExpand(line))
            .into_owned()
    } else {
        // 다음 절과의 빈 줄을 남긴다
        format!("{}\n{line}\n", trim_end_newlines(&section_text))
    };
    let mut out: Vec<String> = lines[..=head].iter().map(|s| (*s).to_string()).collect();
    out.push(body);
    out.extend(lines[end..].iter().map(|s| (*s).to_string()));
    out.join("\n")
}

/// 링크 대상 — `wiki/` 뒤 경로(확장자 없이). 같은 대상 찾기는 이것으로, 적는 링크는 템플릿 꼴 `[[wiki/…]]` 로
fn wiki_target(rel: &str) -> String {
    let path = rel.strip_prefix("wiki/").unwrap_or(rel);
    path.strip_suffix(".md").unwrap_or(path).to_string()
}

/// 새 주제 페이지 제목 — 슬러그 `desktop-app` 을 템플릿 주제 꼴 `Desktop App` 으로(영문 낱말 첫 글자만 키운다)
fn topic_title(slug: &str) -> String {
    slug.split(['-', '_'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// 주제 링크에 보일 이름 — 주제 페이지의 `# 제목`, 없으면 슬러그에서
fn topic_label(vault: &Path, slug: &str) -> String {
    read_rel(vault, &format!("wiki/topics/{slug}.md"))
        .and_then(|text| {
            text.lines()
                .find_map(|l| l.strip_prefix("# ").map(|t| t.trim().to_string()))
        })
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| topic_title(slug))
}

fn ensure_topic_page(vault: &Path, slug: &str) -> Fallible<bool> {
    let rel = format!("wiki/topics/{slug}.md");
    if vault.join(&rel).exists() {
        return Ok(false);
    }
    let text = [
        "---",
        "type: topic",
        "up:",
        "---",
        "",
        &format!("# {}", topic_title(slug)),
        "",
        "## Related Notes",
    ]
    .join("\n");
    write_rel(vault, &rel, &format!("{text}\n"))?;
    Ok(true)
}

/// 이번 페이지들에 기존 노트 링크를 건다 — 본문에 이름이 있으면 첫 언급만 `[[slug|이름]]`.
/// 짧은 이름(3자 이하)은 흔한 말과 겹쳐 건너뛴다
pub fn autolink_pages(vault: &Path, rels: &[String]) -> Fallible<usize> {
    let cache = PageCache::default();
    let targets: Vec<(String, String, String)> = list_docs(&cache, vault)?
        .into_iter()
        .filter(|d| d.page.rel.starts_with("wiki/"))
        .filter(|d| {
            mention_terms(&d.page.title, &d.page.slug)
                .iter()
                .any(|t| t.chars().count() >= 4)
        })
        .map(|d| (d.page.rel, d.page.title, d.page.slug))
        .collect();
    let mut applied = 0;
    for rel in rels {
        let Some(mut text) = read_rel(vault, rel) else {
            continue;
        };
        let offset = frontmatter_length(&text);
        for (target_rel, title, slug) in &targets {
            if target_rel == rel {
                continue;
            }
            let body = text[offset..].to_string();
            let doc = MentionDoc {
                rel,
                title: "",
                body: &body,
            };
            let found = unlinked_mentions(target_rel, title, slug, std::slice::from_ref(&doc), 1);
            let Some(first) = found.first() else { continue };
            if first.term.chars().count() < 4 {
                continue;
            }
            if let Some(next) = link_mention(&text, offset, first.line as usize, &first.term, slug)
                && next != text
            {
                text = next;
                applied += 1;
            }
        }
        write_rel(vault, rel, &text)?;
    }
    Ok(applied)
}

fn slug_of(rel: &str) -> String {
    let s = rel.strip_prefix("wiki/").unwrap_or(rel);
    if s.to_lowercase().ends_with(".md") {
        s[..s.len() - 3].to_string()
    } else {
        s.to_string()
    }
}

pub fn assemble_pipeline(git: &Git, input: &AssembleInput<'_>) -> Fallible<AssembleResult> {
    let started = Instant::now();
    let vault = input.vault;
    let date = input.date;
    let mut pages: Vec<AssembledPage> = Vec::new();
    let mut skipped: Vec<(String, String)> = Vec::new();
    // 옛 판 Set — 넣은 순서
    let mut topics: Vec<String> = Vec::new();

    for draft in input.drafts {
        let raw_ref = format!("raw/{}", draft.clipping.raw_name);
        for page in &draft.pages {
            let prev = read_rel(vault, &page.rel);
            // 남의 파일을 AI 출력으로 덮지 않는다 — 갱신 대상이 아니면 탈락으로 남긴다
            if prev.is_some() && !draft.updatable.contains(&page.rel) {
                skipped.push((
                    page.rel.clone(),
                    "이미 있는 페이지라 건드리지 않았어요".into(),
                ));
                continue;
            }
            let mut sources = existing_sources(vault, &page.rel);
            if !sources.contains(&raw_ref) {
                sources.push(raw_ref.clone());
            }
            if let Some(source) = &draft.clipping.source
                && !sources.contains(source)
            {
                sources.push(source.clone());
            }
            let fm = frontmatter(
                &page.kind,
                &page.topics,
                &page.status,
                &sources,
                &existing_created(vault, &page.rel, date),
                date,
            );
            write_rel(
                vault,
                &page.rel,
                &format!("{fm}\n\n{}\n", body_of_page(page).trim_end()),
            )?;
            pages.push(AssembledPage {
                rel: page.rel.clone(),
                kind: if prev.is_none() {
                    PageKind::Created
                } else {
                    PageKind::Updated
                },
                title: page.title.clone(),
                topics: page.topics.clone(),
            });
            for t in &page.topics {
                if !topics.contains(t) {
                    topics.push(t.clone());
                }
            }
        }
    }

    // 새로 쓴 뒤 전체 목록 기준으로 한 번
    autolink_pages(
        vault,
        &pages.iter().map(|p| p.rel.clone()).collect::<Vec<_>>(),
    )?;

    for slug in &topics {
        ensure_topic_page(vault, slug)?;
        let rel = format!("wiki/topics/{slug}.md");
        for page in pages.iter().filter(|p| p.topics.contains(slug)) {
            let target = wiki_target(&page.rel);
            let current = read_rel(vault, &rel).unwrap_or_default();
            let next = append_link(
                &current,
                "## Related Notes",
                &link_line(&target, &page.title),
                &target,
            );
            if next != current {
                write_rel(vault, &rel, &next)?;
            }
        }
    }

    // 주제 링크에 보일 이름 — 주제마다 한 번 읽는다
    let labels: HashMap<&str, String> = topics
        .iter()
        .map(|slug| (slug.as_str(), topic_label(vault, slug)))
        .collect();

    // 링크가 하나도 없는 페이지는 점검에 "다른 곳으로 안 이어지는 페이지" 로 잡힌다 — 주제 페이지로 길을 하나 낸다.
    // 템플릿(templates/wiki-concept.md)의 `## Connections` 절에 단다
    for page in pages.iter().filter(|p| !p.topics.is_empty()) {
        let Some(text) = read_rel(vault, &page.rel) else {
            continue;
        };
        if text[frontmatter_length(&text)..].contains("[[") {
            continue;
        }
        let mut next = text;
        for topic in &page.topics {
            let target = format!("topics/{topic}");
            let line = link_line(&target, &labels[topic.as_str()]);
            next = append_link(&next, "## Connections", &line, &target);
        }
        write_rel(vault, &page.rel, &next)?;
    }

    let mut index = read_rel(vault, "wiki/INDEX.md").unwrap_or_default();
    for page in &pages {
        let target = wiki_target(&page.rel);
        let line = link_line(&target, &page.title);
        index = append_link(&index, "## Articles", &line, &target);
    }
    for slug in &topics {
        let target = format!("topics/{slug}");
        let line = link_line(&target, &labels[slug.as_str()]);
        index = append_link(&index, "## Topics", &line, &target);
    }
    write_rel(vault, "wiki/INDEX.md", &index)?;
    let mut map = read_rel(vault, "wiki/TOPIC_MAP.md").unwrap_or_default();
    for slug in &topics {
        let target = format!("topics/{slug}");
        let line = link_line(&target, &labels[slug.as_str()]);
        map = append_link(&map, "## Root Topics", &line, &target);
    }
    write_rel(vault, "wiki/TOPIC_MAP.md", &map)?;

    // run-log
    let processed = input.drafts.len();
    let created = pages.iter().filter(|p| p.kind == PageKind::Created).count();
    let updated = pages.iter().filter(|p| p.kind == PageKind::Updated).count();
    let summary_full = format!("위키 초안: 자료 {processed}개 → 새 {created}·갱신 {updated}");
    let summary = cut_bytes(&summary_full, 200);
    let author = input.author_slug;
    let mut run_log_rel = format!("outputs/runs/{date}-ingest-{author}.md");
    let mut n = 2;
    while vault.join(&run_log_rel).exists() {
        run_log_rel = format!("outputs/runs/{date}-ingest-{author}-{n}.md");
        n += 1;
    }
    let notes: Vec<String> = pages
        .iter()
        .map(|p| format!("\"[[{}|{}]]\"", slug_of(&p.rel), quote_title(&p.title)))
        .collect();
    let sources: Vec<String> = input
        .drafts
        .iter()
        .map(|d| {
            let s = d
                .clipping
                .source
                .clone()
                .unwrap_or_else(|| format!("raw/{}", d.clipping.raw_name));
            format!("\"{s}\"")
        })
        .collect();
    let measured = input.measure.map(|m| IngestMeasure {
        assemble_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        ..m
    });
    let mut lines: Vec<String> = vec![
        "---".into(),
        "type: run-log".into(),
        "kind: ingest".into(),
        format!("run_date: \"{date}\""),
        format!("author: {author}"),
        format!("summary: \"{summary}\""),
        "pr:".into(),
        format!("processed: {processed}"),
        format!("new_notes: {created}"),
        format!("updated_notes: {updated}"),
        "tags: []".into(),
        "sources:".into(),
    ];
    lines.extend(sources.iter().map(|s| format!("  - {s}")));
    lines.push("notes:".into());
    lines.extend(notes.iter().map(|n| format!("  - {n}")));
    lines.extend([
        "---".into(),
        String::new(),
        format!("# {date} ingest"),
        String::new(),
        "## Summary".into(),
        String::new(),
        summary.to_string(),
        String::new(),
        "## Details".into(),
        String::new(),
    ]);
    for d in input.drafts {
        let rels = d
            .pages
            .iter()
            .map(|p| p.rel.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let shown = if rels.is_empty() {
            "초안 없음".to_string()
        } else {
            rels
        };
        lines.push(format!("- {}: {shown}", d.clipping.raw_name));
    }
    if let Some(m) = measured {
        lines.push(format!(
            "- 소요: 준비 {} · 초안 {} · 정리 {}",
            sec(m.prepare_ms),
            sec(m.draft_ms),
            sec(m.assemble_ms)
        ));
        lines.push(format!(
            "- 초안 입력: {}자 (호출 {}회)",
            grouped(m.prompt_chars),
            m.draft_calls
        ));
    }
    lines.extend([String::new(), "## Dropped / Issues".into(), String::new()]);
    let issues = if skipped.is_empty() {
        let rec: Vec<String> = input
            .drafts
            .iter()
            .filter_map(|d| {
                d.clipping
                    .duplicate_of
                    .as_ref()
                    .map(|dup| format!("- 재클리핑: {} (기존 {dup} 갱신)", d.clipping.raw_name))
            })
            .collect();
        if rec.is_empty() {
            "없음".to_string()
        } else {
            rec.join("\n")
        }
    } else {
        skipped
            .iter()
            .map(|(rel, reason)| format!("- 탈락: {rel} — {reason}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    lines.push(issues);
    lines.push(String::new());
    write_rel(vault, &run_log_rel, &lines.join("\n"))?;

    // 넣은 페이지가 없으면 커밋하지 않는다 — 파이프라인이 실패로 돌린다
    if !pages.is_empty() {
        let mut slugs: Vec<String> = Vec::new();
        for p in &pages {
            let s = slug_of(&p.rel);
            if !slugs.contains(&s) {
                slugs.push(s);
            }
        }
        // 템플릿 보관함은 실행 기록이 INDEX 에서 닿아야 검증을 넘는다 — outputs 허브에 한 줄
        let run_name = run_log_rel.trim_start_matches("outputs/");
        doki_vault::link_from_hub(
            vault,
            doki_vault::OUTPUTS_HUB,
            &format!("Ingest {date}"),
            run_name,
        )?;
        git.run(vault, &["add", "-A", "--", "wiki", "outputs"])?;
        let message = format!(
            "feat: ingest {processed} clippings into wiki ({})",
            slugs.join(", ")
        );
        git.run(vault, &["commit", "-q", "-m", &message])?;
    }
    Ok(AssembleResult {
        pages,
        skipped,
        topics,
        run_log_rel,
    })
}
