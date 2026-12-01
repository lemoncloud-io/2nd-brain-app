//! `.base` 표의 입력 — `.base` 원문과 보관함 md 의 속성(Electron 판 `vault/base-service.ts` 의 읽기 쪽).
//! 식·필터·뷰 계산은 화면이 아는 말(사전 문장)과 한 몸이라 렌더러의 `shared/bases` 가 한다 — 여기서는 파일을 읽어 모으기만 한다.
//! Obsidian 은 보관함 전체를 보므로 `DOC_ROOTS` 로 좁히지 않는다 — 무엇을 뺄지는 그 파일의 filters 가 정한다.
//! ui-hangul-ignore: 개발자 주석

use std::fs;
use std::path::Path;

use doki_vault::{DocExtraError, TreeEntryKind, resolve_in_vault, vault_tree};
use serde::Serialize;
use serde_json::{Map, Value};
use specta::Type;

use crate::collate::Collator;
use crate::docs::{PageCache, read_page};
use crate::tags::page_tags;

/// 한 번에 읽는 노트 수 — 지금 가장 큰 보관함(1809장)의 열 배다. 넘으면 앞에서부터 자르고 그 사실을 화면에 말한다
pub const BASE_NOTE_LIMIT: usize = 20000;

/// 식이 보는 노트 한 장 — 파일 정보와 속성(`tags` 는 속성과 본문 #태그의 합집합)
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BaseNoteInput {
    pub rel: String,
    /// 확장자를 뺀 이름
    pub basename: String,
    /// 담긴 폴더(맨 위면 빈 문자열)
    pub folder: String,
    /// 맨 위 속성 — YAML 값 그대로(JSON). TS 쪽은 unknown 으로 적는다
    #[specta(type = std::collections::HashMap<String, specta_typescript::Unknown>)]
    pub props: Map<String, Value>,
    #[specta(type = u32)]
    pub mtime_ms: f64,
    #[specta(type = u32)]
    pub size: f64,
}

/// 보관함이 너무 커서 앞에서부터 잘라 읽었다 — 화면이 사실대로 말하려면 둘 다 필요하다
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
pub struct BaseTruncated {
    pub seen: u32,
    pub total: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BaseSource {
    /// `.base` 원문
    pub text: String,
    /// 보관함 md — 경로순
    pub notes: Vec<BaseNoteInput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub truncated: Option<BaseTruncated>,
}

/// `.base` 파일 하나의 원문과 표에 넣을 노트들. `.base` 가 아니거나 보관함 밖이면 `BaseInvalid`, 못 읽으면 `BaseMissing`
pub fn base_source(
    cache: &PageCache,
    vault: &Path,
    rel: &str,
) -> Result<BaseSource, DocExtraError> {
    let full = resolve_in_vault(vault, rel)
        .filter(|_| rel.to_lowercase().ends_with(".base"))
        .ok_or(DocExtraError::BaseInvalid)?;
    let text = fs::read(&full)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .map_err(|_| DocExtraError::BaseMissing)?;

    let tree = vault_tree(vault).map_err(|e| DocExtraError::Io {
        detail: e.to_string(),
    })?;
    let mut docs: Vec<_> = tree
        .into_iter()
        .filter(|e| e.kind == TreeEntryKind::File && e.ext == ".md")
        .collect();
    let collator = Collator::new();
    docs.sort_by(|a, b| collator.cmp(&a.rel, &b.rel));

    let total = docs.len();
    let notes: Vec<BaseNoteInput> = docs
        .into_iter()
        .take(BASE_NOTE_LIMIT)
        .filter_map(|entry| {
            let page = read_page(cache, vault, &entry.rel).ok()?;
            let name = entry.rel.rsplit('/').next().unwrap_or(&entry.rel);
            let mut props = page.frontmatter.clone().unwrap_or_default();
            let tags = page_tags(page.frontmatter.as_ref(), &page.body);
            props.insert(
                "tags".to_string(),
                Value::Array(tags.into_iter().map(Value::String).collect()),
            );
            Some(BaseNoteInput {
                basename: name.strip_suffix(".md").unwrap_or(name).to_string(),
                folder: entry
                    .rel
                    .rfind('/')
                    .map_or(String::new(), |at| entry.rel[..at].to_string()),
                props,
                mtime_ms: entry.mtime_ms,
                size: entry.size,
                rel: entry.rel,
            })
        })
        .collect();
    let truncated = (total > BASE_NOTE_LIMIT).then_some(BaseTruncated {
        seen: notes.len() as u32,
        total: total as u32,
    });
    Ok(BaseSource {
        text,
        notes,
        truncated,
    })
}
