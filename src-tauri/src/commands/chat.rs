//! 채팅 명령 — 질문·멈춤·`/` 목록·압축·다시 답하기·승인 답·대화 목록(Electron 판 `ipc/chat-handlers.ts`).
//! 답은 `chat:event` 로 흐른다. 질문마다 설정의 엔진 CLI 를 확인하고 그 CLI 로 대화의 켜 둔 세션을 쓴다.
//! 대화 id 는 저장 파일 이름이 되므로 모든 명령에서 모양을 확인한다. 노트 쓰기 카드 명령은 `note.rs`,
//! 선택 영역 고치기·위키로 저장은 그 일을 옮기는 슬라이스(s18)가 붙인다. ui-hangul-ignore: 주석

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use doki_chat::attach::{PER_DOC, TOTAL, read_attached};
use doki_chat::images::chat_images_of;
use doki_chat::prompts::chat_system_prompt;
use doki_chat::{
    Answered, AskInput, ChatFailure, ChatImage, ChatMessage, ChatPermissionAnswer,
    ChatPermissionMode, ChatPermissionRequest, ChatSkill, ChatSummary, EngineMaker, SessionBase,
};
use doki_cli::EngineKind;
use doki_engine::mcp::{McpServer, normalize_mcp_servers};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::engine::{EngineCli, engine_cli_of, engine_status};
use crate::error::{CommandError, ErrorCode};
use crate::state::AppState;

/// `/` 목록을 기다리는 상한 — 세션이 열리다 멈추면(느린 MCP 서버 등) 메뉴만 비워 둔다
const SKILLS_TIMEOUT: Duration = Duration::from_secs(20);

/// 대화 id 는 uuid 꼴(`[0-9a-f-]` 36자)만 — 저장 파일 이름이 된다
fn valid_id(id: &str) -> bool {
    id.len() == 36
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b) || b == b'-')
}

/// 질문에 붙인 것 — 그림·`@` 문서·권한 모드
#[derive(Debug, Default, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatAskContext {
    pub images: Option<Vec<ChatImage>>,
    pub mentions: Option<Vec<String>>,
    pub permission_mode: Option<ChatPermissionMode>,
}

#[derive(Debug, Serialize, Type)]
#[serde(
    tag = "status",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum AskOutcome {
    Started { conversation_id: String },
    Failed { reason: ChatFailure },
}

#[derive(Debug, Serialize, Type)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum ChatOutcome {
    Ok,
    Failed { reason: ChatFailure },
}

#[derive(Debug, Serialize, Type)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum SkillsOutcome {
    Ready { skills: Vec<ChatSkill> },
    Failed { reason: ChatFailure },
}

/// 다시 연 대화 — 화면이 다시 읽어 카드를 잃었어도 실행은 답을 기다린다(카드를 되살린다)
#[derive(Debug, Serialize, Type)]
pub struct LoadedChat {
    pub messages: Vec<ChatMessage>,
    pub permission: Option<ChatPermissionRequest>,
}

/// 설정의 엔진 CLI 를 확인한다 — 없거나 미로그인이면 명령 오류 code 그대로
async fn ready_cli(state: &AppState) -> Result<EngineCli, ChatFailure> {
    engine_cli_of(&engine_status(state).await).map_err(|err| ChatFailure::Cli {
        code: err.code_name(),
        detail: err.detail,
    })
}

/// 보관함이 도구를 선언했으면 launch 도구 서버(doki-mcp)를 더한다 — 같은 이름을 사용자가 두었으면 그대로
fn with_launch_server(state: &AppState, mut mcp: Vec<McpServer>) -> Vec<McpServer> {
    let server = state
        .vault_dir()
        .and_then(|vault| state.launcher().chat_server(&vault, state.mcp_server()));
    if let Some(server) = server
        && !mcp.iter().any(|s| s.name == server.name)
    {
        mcp.push(server);
    }
    mcp
}

/// 켜 두는 채팅 세션이 열 때 쓰는 것 — 모델·MCP 는 엔진 설정, 내 Claude 설정 같이 쓰기는 채팅 기본값(질문마다 읽는다)
fn session_base(state: &AppState, cli: &EngineCli) -> SessionBase {
    let settings = state.load_settings();
    let user_settings = settings
        .as_map()
        .get("chatDefaults")
        .and_then(|d| d.get("userSettings"))
        != Some(&serde_json::Value::Bool(false));
    let engine = settings.engine_settings();
    SessionBase {
        engine: cli.kind.name().to_string(),
        cli: cli.path.clone(),
        mcp: with_launch_server(state, normalize_mcp_servers(settings.mcp_servers_raw())),
        user_settings,
        // 설정의 엔진과 지금 도는 CLI 가 다르면(설정을 바꾼 직후) 단계가 그 CLI 의 것이 아닐 수 있다 — 그 CLI 의 단계만 넘긴다
        effort: engine
            .effort
            .filter(|e| cli.kind.effort_levels().contains(&e.as_str())),
        model: engine
            .model
            .or_else(|| crate::engine::default_model(state, cli)),
        env: crate::engine::engine_env(state, cli).into_iter().collect(),
    }
}

/// 질문·다시 답하기·압축의 앞부분 — 보관함을 잡고 엔진 CLI 를 확인해 대화의 세션을 쓰는 엔진 공장을 만든다
async fn prepare(state: &AppState) -> Result<(PathBuf, EngineMaker), ChatFailure> {
    let vault = state.vault_dir().ok_or(ChatFailure::NoVault)?;
    let cli = ready_cli(state).await?;
    let base = session_base(state, &cli);
    let sessions = state.chat_sessions().clone();
    let make: EngineMaker = Arc::new(move |use_, id| sessions.engine_for(id, base.clone(), use_));
    Ok((vault, make))
}

// 빌린 State 를 받는 async 명령은 Result 를 돌려야 한다 — 실패는 모두 Ok(…Failed) 로 오고 Err 는 쓰지 않는다

/// 채팅 질문 — 새 대화이거나 기존 대화 id. 붙인 문서의 본문은 여기서 읽어 싣는다
#[tauri::command(async)]
#[specta::specta]
pub async fn chat_ask(
    state: State<'_, AppState>,
    question: String,
    conversation_id: Option<String>,
    context: Option<ChatAskContext>,
) -> Result<AskOutcome, CommandError> {
    if conversation_id.as_deref().is_some_and(|id| !valid_id(id)) {
        return Ok(AskOutcome::Failed {
            reason: ChatFailure::NoConversation,
        });
    }
    let (vault, make) = match prepare(&state).await {
        Ok(ready) => ready,
        Err(reason) => return Ok(AskOutcome::Failed { reason }),
    };
    let context = context.unwrap_or_default();
    let input = AskInput {
        attached: read_attached(
            &vault,
            &context.mentions.unwrap_or_default(),
            PER_DOC,
            TOTAL,
        ),
        images: chat_images_of(&context.images.unwrap_or_default()),
        mode: context.permission_mode.unwrap_or_default(),
        vault,
        question,
        conversation_id,
    };
    Ok(match state.chat().ask(input, make) {
        Ok((conversation_id, _answering)) => AskOutcome::Started { conversation_id },
        Err(reason) => AskOutcome::Failed { reason },
    })
}

/// `/` 목록 — 그 보관함의 켜 둔 세션에 묻는다. 없으면 새 대화가 이어받을 세션을 하나 연다. Codex 는 스킬이 없다
#[tauri::command(async)]
#[specta::specta]
pub async fn chat_skills(state: State<'_, AppState>) -> Result<SkillsOutcome, CommandError> {
    let Some(vault) = state.vault_dir() else {
        return Ok(SkillsOutcome::Failed {
            reason: ChatFailure::NoVault,
        });
    };
    let cli = match ready_cli(&state).await {
        Ok(cli) => cli,
        Err(reason) => return Ok(SkillsOutcome::Failed { reason }),
    };
    if cli.kind != EngineKind::Claude {
        return Ok(SkillsOutcome::Ready { skills: Vec::new() });
    }
    let listed =
        state
            .chat_sessions()
            .commands(session_base(&state, &cli), &vault, &chat_system_prompt());
    // 늦으면 메뉴만 비운다 — 세션은 그대로 두어 첫 질문이 이어받는다
    let skills = tokio::time::timeout(SKILLS_TIMEOUT, listed)
        .await
        .unwrap_or_default();
    Ok(SkillsOutcome::Ready { skills })
}

#[tauri::command]
#[specta::specta]
pub fn chat_stop(state: State<'_, AppState>, conversation_id: String) {
    if valid_id(&conversation_id) {
        state.chat().stop(&conversation_id);
    }
}

/// 대화 압축 — 질문과 같은 엔진을 쓰지만 대화에는 아무 말도 남기지 않는다. 끝은 이벤트로 알린다
#[tauri::command(async)]
#[specta::specta]
pub async fn chat_compact(
    state: State<'_, AppState>,
    conversation_id: String,
) -> Result<ChatOutcome, CommandError> {
    if !valid_id(&conversation_id) {
        return Ok(ChatOutcome::Failed {
            reason: ChatFailure::NoConversation,
        });
    }
    let (vault, make) = match prepare(&state).await {
        Ok(ready) => ready,
        Err(reason) => return Ok(ChatOutcome::Failed { reason }),
    };
    Ok(match state.chat().compact(&vault, &conversation_id, make) {
        Ok(_) => ChatOutcome::Ok,
        Err(reason) => ChatOutcome::Failed { reason },
    })
}

/// 다시 답하기 — 마지막 답을 지우고 같은 질문에 새 답. `context` 는 그 질문에 붙였던 문서
#[tauri::command(async)]
#[specta::specta]
pub async fn chat_regenerate(
    state: State<'_, AppState>,
    conversation_id: String,
    context: Option<ChatAskContext>,
) -> Result<ChatOutcome, CommandError> {
    if !valid_id(&conversation_id) {
        return Ok(ChatOutcome::Failed {
            reason: ChatFailure::NoConversation,
        });
    }
    let (vault, make) = match prepare(&state).await {
        Ok(ready) => ready,
        Err(reason) => return Ok(ChatOutcome::Failed { reason }),
    };
    let context = context.unwrap_or_default();
    let attached = read_attached(
        &vault,
        &context.mentions.unwrap_or_default(),
        PER_DOC,
        TOTAL,
    );
    let mode = context.permission_mode.unwrap_or_default();
    Ok(
        match state
            .chat()
            .regenerate(&vault, &conversation_id, attached, mode, make)
        {
            Ok(_) => ChatOutcome::Ok,
            Err(reason) => ChatOutcome::Failed { reason },
        },
    )
}

/// 승인 카드의 답 — 보낸 창이 연 보관함의 대화에만, 기다리는 요청에만 답한다. 전달하지 못하면(다른 보관함의 대화·세션 없음)
/// 조용히 끝내지 않고 실패를 돌려준다 — 엔진이 계속 기다리니 화면이 카드를 되살린다. 이미 답한 요청(늦은 답)은 실패가 아니다
#[tauri::command]
#[specta::specta]
pub fn chat_answer_permission(
    state: State<'_, AppState>,
    conversation_id: String,
    request_id: String,
    answer: ChatPermissionAnswer,
) -> Result<(), CommandError> {
    let undelivered = |why: &str| {
        Err(CommandError::new(
            ErrorCode::PermissionUndelivered,
            format!("{why}: {conversation_id}"),
        ))
    };
    let current = state.vault_dir();
    if current.is_none() || state.chat().conversation_vault(&conversation_id) != current {
        return undelivered("not a conversation of the open vault");
    }
    match state
        .chat()
        .answer_permission(&conversation_id, &request_id, answer)
    {
        Answered::NoSession => undelivered("no session"),
        Answered::Sent | Answered::Late => Ok(()),
    }
}

/// 보관함별 대화 목록 — 최근순
#[tauri::command]
#[specta::specta]
pub fn chat_list(state: State<'_, AppState>) -> Vec<ChatSummary> {
    let Some(vault) = state.vault_dir() else {
        return Vec::new();
    };
    state.chat().store().list(&vault).unwrap_or_else(|err| {
        crate::doki_warn!("could not list chats: {err}");
        Vec::new()
    })
}

#[tauri::command]
#[specta::specta]
pub fn chat_load(state: State<'_, AppState>, conversation_id: String) -> Option<LoadedChat> {
    let vault = state.vault_dir()?;
    if !valid_id(&conversation_id) {
        return None;
    }
    let loaded = state
        .chat()
        .store()
        .load(&vault, &conversation_id)
        .unwrap_or_else(|err| {
            crate::doki_warn!("could not read a chat: {err}");
            None
        })?;
    // 정리로 기록이 지워진 카드는 되돌리기 버튼 대신 "기록 없음" 으로 보인다
    let mut messages = loaded.messages;
    if let Some(desk) = state.notes() {
        for changes in messages.iter_mut().filter_map(|m| m.changes.as_mut()) {
            doki_note::mark_pruned(changes, |id| desk.has(&vault, id));
        }
    }
    Some(LoadedChat {
        messages,
        permission: state.chat().pending_for(&conversation_id),
    })
}

#[tauri::command]
#[specta::specta]
pub fn chat_rename(state: State<'_, AppState>, conversation_id: String, title: String) -> bool {
    let Some(vault) = state.vault_dir() else {
        return false;
    };
    if !valid_id(&conversation_id) {
        return false;
    }
    let renamed = state
        .chat()
        .store()
        .rename(&vault, &conversation_id, &title)
        .unwrap_or(false);
    if renamed {
        state.chat().rename(&conversation_id, &title);
    }
    renamed
}

/// 대화를 지운다 — 도는 답을 끊고 그 대화의 세션을 끈다
#[tauri::command]
#[specta::specta]
pub fn chat_remove(state: State<'_, AppState>, conversation_id: String) -> bool {
    let Some(vault) = state.vault_dir() else {
        return false;
    };
    if !valid_id(&conversation_id) {
        return false;
    }
    state.chat().forget(&conversation_id);
    state.chat_sessions().close(&conversation_id);
    state
        .chat()
        .store()
        .remove(&vault, &conversation_id)
        .unwrap_or(false)
}
