//! 위키 목록·문서 목록·태그·검색 명령(Electron 판 `wiki-handlers.ts` listWikiPages·listVaultDocs·listTags,
//! `search-handlers.ts` searchWiki). 파싱은 doki-wiki 가, 파일이 바뀌지 않았으면 `AppState` 의 파싱 캐시를 쓴다.
//! ui-hangul-ignore: 개발자 주석

use std::path::PathBuf;

use doki_verify::{VerifyLane, VerifyOutcome};
use doki_wiki::{GraphPageInput, LintFinding, Mention, SearchHit, TagEntry, WikiListEntry};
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
        crate::doki_warn!("could not {what}: {err}");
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
/// 그래프 입력 — 보관함 전체 md(`raw/`·`Clippings/`·`templates/`·숨김 밖). 점·선·묶음은 화면이 만든다
#[tauri::command(async)]
#[specta::specta]
pub fn wiki_list_graph_pages(
    state: State<'_, AppState>,
) -> Result<Vec<GraphPageInput>, CommandError> {
    let dir = vault_of(&state)?;
    doki_wiki::list_graph_pages(state.pages(), &dir)
        .map_err(failed(ErrorCode::GraphFailed, "list the graph"))
}

/// 링크 없는 언급 줄 수 상한(옛 판 기본값)
const MENTION_LIMIT: usize = 50;

/// 다른 문서가 이 문서 이름을 링크 없이 적은 줄 — 문서를 못 읽으면 빈 목록
#[tauri::command(async)]
#[specta::specta]
pub fn wiki_unlinked_mentions(
    state: State<'_, AppState>,
    rel: String,
) -> Result<Vec<Mention>, CommandError> {
    if rel.is_empty() {
        return Err(CommandError::bare(ErrorCode::BadPath));
    }
    let dir = vault_of(&state)?;
    doki_wiki::vault_mentions(state.pages(), &dir, &rel, MENTION_LIMIT)
        .map_err(failed(ErrorCode::MentionsFailed, "list mentions"))
}

/// 점검 탭 — 구조 점검(끊긴 링크·들어오는 링크 없음·나가는 링크 없음) + 병합 전 검증(레인 없음)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct LintReport {
    pub structure: Vec<LintFinding>,
    pub verify: VerifyOutcome,
}

#[tauri::command(async)]
#[specta::specta]
pub fn wiki_lint(state: State<'_, AppState>) -> Result<LintReport, CommandError> {
    let dir = vault_of(&state)?;
    let git = state
        .git()
        .ok_or_else(|| CommandError::bare(ErrorCode::GitMissing))?;
    // wiki/ 가 없는 폴더는 구조 결함 없음 — 검증 판정은 그대로 돌린다
    let pages = doki_wiki::wiki_pages(state.pages(), &dir)
        .map_err(failed(ErrorCode::ListFailed, "read pages for the lint"))?;
    // git 기록이 없으면 기본 브랜치를 못 읽는다 — 그때도 검증은 돌고, git 을 쓰는 점검이 결함으로 알린다
    let base = doki_vault::default_branch_of(git, &dir)
        .ok()
        .flatten()
        .unwrap_or("main");
    Ok(LintReport {
        structure: doki_wiki::lint_structure(&pages),
        verify: doki_verify::verify_vault(git, &dir, base, VerifyLane::None),
    })
}
