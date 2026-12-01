//! 채팅 곁일 명령 — 선택 영역 고치기·채팅 답 저장·대화 위키로 저장(Electron 판 `ipc/chat-handlers.ts` 의 inlineEdit·
//! cancelInlineEdit·saveChatAnswer·saveChatToWiki). 프롬프트·답 풀기는 doki-chat `inline_edit`, 저장 규칙은 doki-note `save`.
//! 실패는 종류로 돌려주고 문장은 렌더러 사전이 만든다(Rust 는 화면 말을 갖지 않는다). ui-hangul-ignore: 주석

use std::path::{Path, PathBuf};

use doki_chat::inline_edit::{
    InlineEditAnswer, InlineEditFailure, InlineEditRequest, check_request, inline_edit_prompt,
};
use doki_engine::oneshot::Job;
use doki_note::save::{SaveFailure, add_answer, add_text};
use doki_vault::{is_vault_file, resolve_in_vault};
use serde::Deserialize;
use specta::Type;
use tauri::State;

use crate::engine::{EngineRun, create_engine, engine_cli_of, engine_status};
use crate::state::AppState;

/// 고른 글을 지시대로 고친 제안 하나 — 파일은 쓰지 않는다. 한 번에 하나만 돈다
#[tauri::command]
#[specta::specta]
pub async fn chat_inline_edit(
    state: State<'_, AppState>,
    request: InlineEditRequest,
) -> Result<String, InlineEditFailure> {
    let vault = state.vault_dir().ok_or(InlineEditFailure::NoVault)?;
    if !is_vault_file(&request.rel) || resolve_in_vault(&vault, &request.rel).is_none() {
        return Err(InlineEditFailure::BadRequest);
    }
    let run = state.inline().begin(&vault)?;
    let state_ref: &AppState = &state;
    let proposed = async {
        check_request(&request)?;
        let cli = engine_cli_of(&engine_status(state_ref).await).map_err(|err| {
            InlineEditFailure::Cli {
                code: err.code_name(),
                detail: err.detail,
            }
        })?;
        if run.is_canceled() {
            return Err(InlineEditFailure::Canceled);
        }
        let engine = std::sync::Arc::new(create_engine(state_ref, EngineRun::Aside, &cli));
        run.set_engine(std::sync::Arc::clone(&engine));
        let job = Job {
            vault_dir: vault.clone(),
            prompt: inline_edit_prompt(&request),
        };
        let mut answer = InlineEditAnswer::default();
        engine.run(&job, &mut |event| answer.push(&event)).await;
        answer.finish()
    }
    .await;
    state.inline().end(&run);
    proposed
}

/// 고치던 보관함 일만 끊는다
#[tauri::command]
#[specta::specta]
pub fn chat_inline_edit_cancel(state: State<'_, AppState>) {
    if let Some(vault) = state.vault_dir() {
        state.inline().cancel(&vault);
    }
}

/// 바깥에서 온 글(첫 실행 샘플)을 위키화 입력함에 담는다
#[derive(Debug, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SaveChatInput {
    pub vault_dir: Option<String>,
    pub conversation_id: String,
    pub question: String,
    pub answer: String,
    /// 저장 출처 — 기본 `chat:<conversationId>`
    pub source: Option<String>,
}

/// 채팅 답을 질의 답 노트로 남긴다
#[derive(Debug, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SaveAnswerInput {
    pub vault_dir: Option<String>,
    pub question: String,
    pub answer: String,
    /// 답이 근거로 쓴 보관함 문서
    pub refs: Vec<String>,
}

fn saving(state: &AppState) -> Result<(&doki_git::Git, PathBuf), SaveFailure> {
    let vault = state.vault_dir().ok_or(SaveFailure::NoVault)?;
    let git = state.git().ok_or(SaveFailure::GitMissing)?;
    Ok((git, vault))
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// 바깥에서 온 글을 위키화 입력함(`Clippings/`)에 담는다 — 돌려주는 것은 만든 파일의 절대경로
#[tauri::command(async)]
#[specta::specta]
pub fn chat_save_to_wiki(
    state: State<'_, AppState>,
    payload: SaveChatInput,
) -> Result<String, SaveFailure> {
    let (git, vault) = saving(&state)?;
    let source = payload
        .source
        .unwrap_or_else(|| format!("chat:{}", payload.conversation_id));
    let origin = payload.vault_dir.map(PathBuf::from);
    add_text(
        git,
        &vault,
        origin.as_deref(),
        &payload.question,
        &payload.answer,
        &source,
        jiff::Timestamp::now(),
    )
    .map(|path| path_text(&path))
}

/// 채팅 답을 `outputs/` 의 질의 답 노트로 남긴다 — 위키화 입력함이 아니다(보관함 규칙)
#[tauri::command(async)]
#[specta::specta]
pub fn chat_save_answer(
    state: State<'_, AppState>,
    payload: SaveAnswerInput,
) -> Result<String, SaveFailure> {
    let (git, vault) = saving(&state)?;
    let origin = payload.vault_dir.map(PathBuf::from);
    add_answer(
        git,
        &vault,
        origin.as_deref(),
        &payload.question,
        &payload.answer,
        &payload.refs,
        jiff::Timestamp::now(),
    )
    .map(|path| path_text(&path))
}
