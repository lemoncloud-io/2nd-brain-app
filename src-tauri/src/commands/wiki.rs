//! 위키 목록·문서 목록·태그·검색 명령(Electron 판 `wiki-handlers.ts` listWikiPages·listVaultDocs·listTags,
//! `search-handlers.ts` searchWiki). 파싱은 doki-wiki 가, 파일이 바뀌지 않았으면 `AppState` 의 파싱 캐시를 쓴다.
//! ui-hangul-ignore: 개발자 주석

use std::path::PathBuf;

use doki_wiki::{SearchHit, TagEntry, WikiListEntry};
use serde::Serialize;
use specta::Type;
use tauri::State;

use crate::error::{CommandError, ErrorCode};
use crate::state::AppState;

fn vault_of(state: &AppState) -> Result<PathBuf, CommandError> {
    state
        .vault_dir()
        .ok_or_else(|| CommandError::bare(ErrorCode::NoVault))
}

fn failed(code: ErrorCode, what: &str) -> impl Fn(std::io::Error) -> CommandError + '_ {
    move |err| {
        eprintln!("[doki] could not {what}: {err}");
        CommandError::new(code, err)
    }
}

/// 문서 목록 한 줄 — 본문은 빼고 목록에 필요한 것만(IPC 로 보관함 전체 본문이 건너가지 않게)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct VaultDocEntry {
    pub rel: String,
    pub title: String,
}

/// `wiki/` 하위 모든 문서 — 경로순, 보관함 파일로 이어지는 링크 표시까지. wiki/ 가 없는 폴더는 빈 목록
#[tauri::command(async)]
#[specta::specta]
pub fn wiki_list_pages(state: State<'_, AppState>) -> Result<Vec<WikiListEntry>, CommandError> {
    let dir = vault_of(&state)?;
    doki_wiki::list_wiki(state.pages(), &dir)
        .map_err(failed(ErrorCode::ListFailed, "list wiki pages"))
}

/// 검색·채팅이 보는 문서 루트의 문서 — 경로순
#[tauri::command(async)]
#[specta::specta]
pub fn vault_list_docs(state: State<'_, AppState>) -> Result<Vec<VaultDocEntry>, CommandError> {
    let dir = vault_of(&state)?;
    let docs = doki_wiki::list_docs(state.pages(), &dir)
        .map_err(failed(ErrorCode::DocsFailed, "list documents"))?;
    Ok(docs
        .into_iter()
        .map(|d| VaultDocEntry {
            rel: d.page.rel,
            title: d.page.title,
        })
        .collect())
}

/// 태그 표 — 많이 쓴 순
#[tauri::command(async)]
#[specta::specta]
pub fn wiki_list_tags(state: State<'_, AppState>) -> Result<Vec<TagEntry>, CommandError> {
    let dir = vault_of(&state)?;
    let docs = doki_wiki::list_docs(state.pages(), &dir)
        .map_err(failed(ErrorCode::TagsFailed, "list tags"))?;
    Ok(doki_wiki::tag_index(
        docs.iter()
            .map(|d| (d.page.rel.as_str(), d.page.tags.as_slice())),
    ))
}

/// 보관함 검색 — 키워드(BM25, 한글 부분 일치), `#태그` 는 거르개. limit 이 없거나 0 이면 20
#[tauri::command(async)]
#[specta::specta]
pub fn search_wiki(
    state: State<'_, AppState>,
    query: String,
    limit: Option<u32>,
) -> Result<Vec<SearchHit>, CommandError> {
    // 옛 판처럼 보관함부터 본다 — 빈 질의라도 보관함이 없으면 그 사유
    let dir = vault_of(&state)?;
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    let docs = doki_wiki::list_docs(state.pages(), &dir)
        .map_err(failed(ErrorCode::SearchFailed, "search the vault"))?;
    let pages: Vec<_> = docs.into_iter().map(|d| d.page).collect();
    let limit = limit.and_then(|n| usize::try_from(n).ok());
    Ok(doki_wiki::search_vault(&pages, &query, limit))
}
