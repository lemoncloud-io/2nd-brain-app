//! 채팅 서비스 — 대화별 실행 하나, 스트리밍 이벤트·참조 칩·세션 이어가기·승인 카드를 맡는다(Electron 판 `chat-service.ts`).
//! 대화는 [`ChatStore`] 에 남기고, 메모리에는 실행 중 상태(도는 엔진·멈춤 요청·기다리는 승인·"계속 허용" 규칙)만 둔다.
//! 노트 쓰기 창구([`NoteDesk`])가 붙어 있으면 질문마다 노트 실행을 준비해 쓰는 턴으로 묻고, 끝에 판정한 변경 카드를 낸다.
//! ui-hangul-ignore: AI 에게 보내는 지시·개발자 주석

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use doki_engine::{EngineEvent, EngineUsage, FailReason};
use doki_note::{ChangeSet, NoteDesk, PreparedNote};
use regex::Regex;
use tokio::task::JoinHandle;

use crate::allow::{SessionRule, session_allows, session_rule_of};
use crate::cited::cited_rels;
use crate::pool::SessionUse;
use crate::prompts::{Attached, ChatTurn, chat_message, chat_system_prompt};
use crate::session::{ChatEngine, ChatPermissionMode, Job};
use crate::store::ChatStore;
use crate::turn::{STOPPED_MARK, keeps_files, keeps_new_answer, last_turn};
use crate::types::{
    ChatEvent, ChatFailReason, ChatFailure, ChatImage, ChatMessage, ChatNotice,
    ChatPermissionAnswer, ChatPermissionRequest,
};
use crate::utf16_prefix;

/// 다시 답하기에서 질문 뒤에 붙인다 — CLI 세션에는 지운 답이 남아 있다
const REGENERATE_NOTE: &str = "(앞의 답은 지웠어요. 같은 질문에 처음부터 새로 답해 주세요.)";

/// 용도·대화 id → 그 대화의 엔진(켜 둔 세션의 턴 하나)
pub type EngineMaker = Arc<dyn Fn(SessionUse, &str) -> Arc<dyn ChatEngine> + Send + Sync>;
pub type Emit = Arc<dyn Fn(&str, ChatEvent) + Send + Sync>;

/// 실패 원문의 종류 — 이어가려던 세션이 사라진 것만 새 세션으로 다시 묻는다. 앞 종류(한도·너무 긺·붐빔·네트워크)가 먼저 이긴다
/// (Electron 판 `classifyEngineFailure` 순서 그대로)
static EARLIER_KINDS: LazyLock<[Regex; 4]> = LazyLock::new(|| {
    [
        r"(?i)usage limit|rate[ _-]?limit|quota|\b429\b|too many requests|insufficient_quota",
        r"(?i)context (?:length|window)|prompt is too long|maximum context|token limit",
        r"(?i)overloaded|server error|\b50[23]\b|temporarily unavailable",
        r"(?i)ENOTFOUND|ECONNREFUSED|ETIMEDOUT|network|fetch failed|getaddrinfo",
    ]
    .map(|p| Regex::new(p).expect("failure pattern"))
});
static SESSION_EXPIRED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)no conversation found|no rollout found|session not found|no such session|--resume|세션을 찾을 수 없|세션이 만료")
        .expect("session pattern")
});

pub fn session_expired(raw: &str) -> bool {
    !EARLIER_KINDS.iter().any(|p| p.is_match(raw)) && SESSION_EXPIRED.is_match(raw)
}

struct Conversation {
    title: String,
    messages: Vec<ChatMessage>,
    session_id: Option<String>,
    running: bool,
    /// 실행 시작 시점에 잡은 보관함 — 실행 중 보관함이 바뀌어도 이 값으로 돈다
    vault: PathBuf,
}

struct PendingRequest {
    id: String,
    tool: String,
    target: String,
    rule: Option<String>,
}

#[derive(Default)]
struct Inner {
    conversations: HashMap<String, Conversation>,
    engines: HashMap<String, Arc<dyn ChatEngine>>,
    /// 엔진을 만들기 전에 온 멈춤도 놓치지 않는다
    stop_requested: HashSet<String>,
    /// "이 대화에서 계속 허용" 한 규칙 — 메모리만, 앱을 다시 켜면 사라진다
    session_allowed: HashMap<String, Vec<SessionRule>>,
    /// 화면의 답을 기다리는 승인 요청 — 화면을 다시 열면 카드를 되살린다
    pending: HashMap<String, Vec<PendingRequest>>,
}

/// 승인 카드의 답이 어떻게 됐나 — Late = 이미 답했거나 끝난 요청(늦은 답, 실패 아님), NoSession = 요청은 기다리는데 세션이 없다
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answered {
    Sent,
    Late,
    NoSession,
}

pub struct ChatService {
    inner: Mutex<Inner>,
    store: ChatStore,
    emit: Emit,
    /// 노트 쓰기 창구 — 앱이 git 을 찾은 뒤 붙인다. 없으면 질문은 읽기 전용 턴이다
    notes: Mutex<Option<Arc<NoteDesk>>>,
}

/// 질문 하나
#[derive(Debug, Clone, Default)]
pub struct AskInput {
    pub vault: PathBuf,
    pub question: String,
    pub conversation_id: Option<String>,
    /// 이 질문에 `@` 로 붙인 문서 본문 — 부르는 쪽이 읽어 예산 안에서 자른다
    pub attached: Vec<Attached>,
    pub mode: ChatPermissionMode,
    pub images: Vec<ChatImage>,
}

/// 답 하나를 받는 데 필요한 것
struct AnswerInput {
    id: String,
    question: String,
    vault: PathBuf,
    attached: Vec<Attached>,
    mode: ChatPermissionMode,
    images: Vec<ChatImage>,
    /// 다시 답하기가 메모리에서 뗀 앞 답 — 새 답이 남을 때만 저장소에서 바꾼다
    replacing: Option<ChatMessage>,
    make: EngineMaker,
}

fn lock(m: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 절대경로 도구 입력을 보관함 상대로 — macOS /var ↔ /private/var 처럼 cwd 가 realpath 로 바뀌어도 맞게 두 후보로
fn vault_rel(target: &str, bases: &[&Path]) -> Option<String> {
    let target = Path::new(target);
    bases.iter().find_map(|base| {
        let rel = target.strip_prefix(base).ok()?;
        let parts: Vec<String> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        (!parts.is_empty()).then(|| parts.join("/"))
    })
}

impl ChatService {
    pub fn new(store: ChatStore, emit: Emit) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::default(),
            store,
            emit,
            notes: Mutex::new(None),
        })
    }

    pub fn set_notes(&self, desk: Option<Arc<NoteDesk>>) {
        *self.notes.lock().unwrap_or_else(PoisonError::into_inner) = desk;
    }

    pub fn notes(&self) -> Option<Arc<NoteDesk>> {
        self.notes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// 되돌리기·고친 곳 되돌리기가 바꾼 카드를 메모리의 대화에 반영한다 — 카드가 없으면 빈 답으로 붙인다(Electron 판 `applyChanges`)
    pub fn apply_changes(&self, id: &str, changes: &ChangeSet) {
        let mut inner = lock(&self.inner);
        let Some(found) = inner.conversations.get_mut(id) else {
            return;
        };
        if let Some(message) = found
            .messages
            .iter_mut()
            .find(|m| m.changes.as_ref().is_some_and(|c| c.id == changes.id))
        {
            message.changes = Some(changes.clone());
        } else {
            let mut card = ChatMessage::assistant();
            card.changes = Some(changes.clone());
            found.messages.push(card);
        }
    }

    pub fn store(&self) -> &ChatStore {
        &self.store
    }

    fn emit(&self, id: &str, event: ChatEvent) {
        (self.emit)(id, event);
    }

    fn save_failed(&self, id: &str, err: &std::io::Error) {
        eprintln!("[doki] could not save the chat: {err}");
        self.emit(
            id,
            ChatEvent::Fail {
                reason: ChatFailReason::SaveFailed,
            },
        );
    }

    /// 실행 중 대화가 묶인 보관함 — 메모리에 없으면 None
    pub fn conversation_vault(&self, id: &str) -> Option<PathBuf> {
        lock(&self.inner)
            .conversations
            .get(id)
            .map(|c| c.vault.clone())
    }

    /// 앱 재시작 뒤 등 메모리에 없는 대화를 저장소에서 되살린다
    fn revive(&self, inner: &mut Inner, vault: &Path, id: &str) -> bool {
        if inner.conversations.contains_key(id) {
            return true;
        }
        let (Ok(Some(saved)), Ok(Some(title))) =
            (self.store.load(vault, id), self.store.title(vault, id))
        else {
            return false;
        };
        inner.conversations.insert(
            id.to_string(),
            Conversation {
                title,
                messages: saved.messages,
                session_id: saved.session_id,
                running: false,
                vault: vault.to_path_buf(),
            },
        );
        true
    }

    /// 이어서 물을 대화 — 없으면 저장소에서 되살리고, 답하는 중이면 거절한다
    fn idle<'a>(
        &self,
        inner: &'a mut Inner,
        vault: &Path,
        id: &str,
    ) -> Result<&'a mut Conversation, ChatFailure> {
        if !self.revive(inner, vault, id) {
            return Err(ChatFailure::NoConversation);
        }
        let found = inner
            .conversations
            .get_mut(id)
            .ok_or(ChatFailure::NoConversation)?;
        if found.running {
            return Err(ChatFailure::Busy);
        }
        Ok(found)
    }

    /// 질문 — 새 대화이거나 기존 대화 id. 답은 이벤트로 온다
    pub fn ask(
        self: &Arc<Self>,
        input: AskInput,
        make: EngineMaker,
    ) -> Result<(String, JoinHandle<()>), ChatFailure> {
        let AskInput {
            vault,
            question,
            conversation_id,
            attached,
            mode,
            images,
        } = input;
        let id = {
            let mut inner = lock(&self.inner);
            let id = match conversation_id {
                Some(id) => {
                    self.idle(&mut inner, &vault, &id)?;
                    id
                }
                None => {
                    // 제목은 첫 질문 앞 40자
                    let title = utf16_prefix(&question, 40);
                    let saved = self
                        .store
                        .create(&vault, title)
                        .map_err(|_| ChatFailure::SaveFailed)?;
                    inner.conversations.insert(
                        saved.id.clone(),
                        Conversation {
                            title: saved.title,
                            messages: Vec::new(),
                            session_id: None,
                            running: false,
                            vault: vault.clone(),
                        },
                    );
                    saved.id
                }
            };
            let user = ChatMessage::user(&question, images.len());
            let conversation = inner
                .conversations
                .get_mut(&id)
                .ok_or(ChatFailure::NoConversation)?;
            conversation.messages.push(user.clone());
            conversation.running = true;
            let vault = conversation.vault.clone();
            if self.store.append(&vault, &id, user).is_err() {
                conversation.running = false;
                return Err(ChatFailure::SaveFailed);
            }
            id
        };
        let task = tokio::spawn(Arc::clone(self).answer(AnswerInput {
            id: id.clone(),
            question,
            vault,
            attached,
            mode,
            images,
            replacing: None,
            make,
        }));
        Ok((id, task))
    }

    /// 다시 답하기 — 마지막 답을 지우고 같은 질문을 같은 세션에 다시 묻는다. 답이 실패해 질문으로 끝났으면 그 질문을
    pub fn regenerate(
        self: &Arc<Self>,
        vault: &Path,
        id: &str,
        attached: Vec<Attached>,
        mode: ChatPermissionMode,
        make: EngineMaker,
    ) -> Result<JoinHandle<()>, ChatFailure> {
        let (question, replacing, vault) = {
            let mut inner = lock(&self.inner);
            let conversation = self.idle(&mut inner, vault, id)?;
            let turn = last_turn(&conversation.messages).ok_or(ChatFailure::NothingToRegenerate)?;
            if keeps_files(turn.answer.as_ref()) {
                return Err(ChatFailure::FilesRemain);
            }
            if turn.answer.is_some() {
                conversation.messages.pop();
            }
            conversation.running = true;
            (turn.question, turn.answer, conversation.vault.clone())
        };
        Ok(tokio::spawn(Arc::clone(self).answer(AnswerInput {
            id: id.to_string(),
            question,
            vault,
            attached,
            mode,
            images: Vec::new(),
            replacing,
            make,
        })))
    }

    /// 대화의 다음 답 — 질문은 이미 대화에 있다
    async fn answer(self: Arc<Self>, input: AnswerInput) {
        let AnswerInput {
            id,
            question,
            vault,
            attached,
            mode,
            images,
            replacing,
            make,
        } = input;
        let _release = PanicRelease {
            service: &self,
            id: &id,
        };
        let real_vault = std::fs::canonicalize(&vault).unwrap_or_else(|_| vault.clone());
        let injected: Vec<String> = attached.iter().map(|d| d.rel.clone()).collect();
        lock(&self.inner).stop_requested.remove(&id);
        // 위키화 중·다른 대화가 쓰는 중이면 읽기 전용으로 답하고 그 이유를 한 줄 알린다
        let mut writer = self.prepare_note(&vault, &id).await;
        let ignored_only = writer.as_ref().is_some_and(PreparedNote::ignored_only);
        let use_ = if writer.is_some() {
            SessionUse::Note
        } else {
            SessionUse::Chat
        };
        let engine = make(use_, &id);
        let session_id = {
            let mut inner = lock(&self.inner);
            inner.engines.insert(id.clone(), Arc::clone(&engine));
            inner
                .conversations
                .get(&id)
                .and_then(|c| c.session_id.clone())
        };
        let system = chat_system_prompt();
        let mut assistant = ChatMessage::assistant();
        let mut done: Option<(bool, bool)> = None;
        let mut run = RunCtx {
            service: &self,
            id: &id,
            vault: &vault,
            bases: [vault.as_path(), real_vault.as_path()],
            engine: &engine,
            assistant: &mut assistant,
            done: &mut done,
            writer: &mut writer,
        };
        let prompt_for = |resume: bool| {
            // CLI 세션을 앞 턴으로 되감는 옵션은 없다 — 이어 묻는 세션에는 지운 답이 남으므로 새로 답하라는 한 줄을 붙인다
            let asked = if replacing.is_some() && resume {
                format!("{question}\n\n{REGENERATE_NOTE}")
            } else {
                question.clone()
            };
            chat_message(
                &asked,
                &ChatTurn {
                    readonly: use_ != SessionUse::Note,
                    ignored_only,
                    attached: &attached,
                    linked: &[],
                },
            )
        };
        let job = |resume: Option<String>| Job {
            vault_dir: vault.clone(),
            prompt: prompt_for(resume.is_some()),
            system: system.clone(),
            resume,
            mode,
            images: images.clone(),
        };
        let used = session_id.clone();
        let failed = run.once(job(used.clone()), used.is_some()).await;
        if failed {
            // 세션을 잃었다 — 기록하고 새 세션으로 다시 묻는다. 알림은 답 본문에 섞지 않는다
            if let Some(c) = lock(&self.inner).conversations.get_mut(&id) {
                c.session_id = None;
            }
            if let Err(err) = self.store.save_session(&vault, &id, None) {
                eprintln!("[doki] could not save the chat session: {err}");
            }
            self.emit(
                &id,
                ChatEvent::Notice {
                    notices: vec![ChatNotice::ResumeFailed],
                },
            );
            run.once(job(None), false).await;
        }
        if done.is_none() {
            // 엔진이 끝 알림 없이 끊겼다 — 화면이 기다리지 않게 실패로 닫는다
            self.emit(
                &id,
                ChatEvent::Fail {
                    reason: ChatFailReason::RunFailed,
                },
            );
            done = Some((false, false));
        }
        // 엔진이 실패·취소돼도 판정한다 — 반쯤 쓴 파일이 카드 없이 남지 않게. 끝 알림(settle)은 판정 뒤에 간다
        if let Some(run) = writer.take() {
            match tokio::task::spawn_blocking(move || run.finish()).await {
                Ok(Some(changes)) => {
                    assistant.changes = Some(changes.clone());
                    self.emit(&id, ChatEvent::Changes { changes });
                }
                Ok(None) => {}
                Err(err) => {
                    eprintln!("[doki] note run finish failed: {err}");
                    self.emit(
                        &id,
                        ChatEvent::Fail {
                            reason: ChatFailReason::FilesUnchecked,
                        },
                    );
                }
            }
        }
        self.settle(&id, &vault, assistant, &injected, replacing, done);
    }

    /// 노트 실행을 준비한다 — 창구가 없으면 조용히 읽기 전용, 못 쓰면 이유를 알리고 읽기 전용
    async fn prepare_note(&self, vault: &Path, id: &str) -> Option<PreparedNote> {
        let desk = self.notes()?;
        let (vault_dir, conversation) = (vault.to_path_buf(), id.to_string());
        let prepared =
            tokio::task::spawn_blocking(move || desk.prepare(&vault_dir, &conversation)).await;
        let reason = match prepared {
            Ok(Ok(run)) => return Some(run),
            Ok(Err(reason)) => reason,
            Err(err) => {
                eprintln!("[doki] note run prepare failed: {err}");
                doki_note::ReadonlyReason::ReadFailed
            }
        };
        self.emit(
            id,
            ChatEvent::Notice {
                notices: vec![ChatNotice::from(reason)],
            },
        );
        None
    }

    /// 답을 정리한다 — 칩을 고르고, 남길 답을 저장하고, 끝 알림을 저장 뒤에 보낸다
    fn settle(
        &self,
        id: &str,
        vault: &Path,
        mut assistant: ChatMessage,
        injected: &[String],
        replacing: Option<ChatMessage>,
        done: Option<(bool, bool)>,
    ) {
        // 다시 답하기의 새 답이 실패·멈춤·빈 답이면 앞 답을 되살린다
        let restore = replacing.is_some() && !keeps_new_answer(&assistant, done);
        if restore && done == Some((true, false)) {
            self.emit(
                id,
                ChatEvent::Notice {
                    notices: vec![ChatNotice::KeptPrevious],
                },
            );
        }
        let answered = !assistant.refs.is_empty();
        // 칩 = 실은 문서 중 답이 인용했거나 엔진이 Read 한 것(실은 순서) + 그 밖에 Read 한 문서
        let read = std::mem::take(&mut assistant.refs);
        let cited = cited_rels(&assistant.text, injected);
        assistant.refs = injected
            .iter()
            .filter(|rel| cited.contains(rel) || read.contains(rel))
            .chain(read.iter().filter(|rel| !injected.contains(rel)))
            .cloned()
            .collect();
        let keep = !assistant.text.is_empty() || answered || assistant.changes.is_some();
        let kept_message = if restore {
            replacing.clone()
        } else if keep {
            Some(assistant.clone())
        } else {
            None
        };
        if let Some(message) = kept_message
            && let Some(c) = lock(&self.inner).conversations.get_mut(id)
        {
            c.messages.push(message);
        }
        if !restore && keep {
            let saved = match replacing {
                None => self.store.append(vault, id, assistant.clone()),
                // 끝 모양이 달라 바꾸지 못했으면 새 답을 잃지 않게 붙인다
                Some(_) => match self.store.replace_last_answer(vault, id, assistant.clone()) {
                    Ok(true) => Ok(()),
                    Ok(false) => self.store.append(vault, id, assistant.clone()),
                    Err(e) => Err(e),
                },
            };
            if let Err(err) = saved {
                self.save_failed(id, &err);
            }
        }
        if let Some((ok, canceled)) = done {
            self.emit(
                id,
                ChatEvent::Refs {
                    rels: assistant.refs.clone(),
                },
            );
            self.emit(id, ChatEvent::Done { ok, canceled });
        }
        let mut inner = lock(&self.inner);
        if let Some(c) = inner.conversations.get_mut(id) {
            c.running = false;
        }
        inner.engines.remove(id);
        inner.stop_requested.remove(id);
        inner.pending.remove(id);
    }

    /// 대화 압축 — 이어가던 세션에 `/compact` 를 한 번 보낸다. 대화에는 아무 말도 남기지 않는다
    pub fn compact(
        self: &Arc<Self>,
        vault: &Path,
        id: &str,
        make: EngineMaker,
    ) -> Result<JoinHandle<()>, ChatFailure> {
        let (session_id, vault) = {
            let mut inner = lock(&self.inner);
            if !self.revive(&mut inner, vault, id) {
                return Err(ChatFailure::NoConversation);
            }
            let chat = inner
                .conversations
                .get_mut(id)
                .ok_or(ChatFailure::NoConversation)?;
            let Some(session_id) = chat.session_id.clone() else {
                return Err(ChatFailure::NothingToCompact);
            };
            if chat.running {
                return Err(ChatFailure::Busy);
            }
            chat.running = true;
            let vault = chat.vault.clone();
            inner.stop_requested.remove(id);
            (session_id, vault)
        };
        let me = Arc::clone(self);
        let id = id.to_string();
        Ok(tokio::spawn(async move {
            let engine = make(SessionUse::Aside, &id);
            lock(&me.inner)
                .engines
                .insert(id.clone(), Arc::clone(&engine));
            let mut events = engine.run(Job {
                vault_dir: vault.clone(),
                prompt: "/compact".into(),
                // 질문과 같은 규칙이어야 켜 둔 세션이 그대로 받는다
                system: chat_system_prompt(),
                resume: Some(session_id),
                ..Job::default()
            });
            let mut compacted = false;
            // 사용률은 압축이 실제로 일어났을 때만 내보낸다
            let mut last_usage: Option<EngineUsage> = None;
            while let Some(event) = events.recv().await {
                match event {
                    EngineEvent::Compacted => compacted = true,
                    EngineEvent::Session { id: session } => {
                        if let Some(c) = lock(&me.inner).conversations.get_mut(&id) {
                            c.session_id = Some(session.clone());
                        }
                        if let Err(err) = me.store.save_session(&vault, &id, Some(&session)) {
                            eprintln!("[doki] could not save the chat session: {err}");
                        }
                    }
                    EngineEvent::Usage { usage } => last_usage = Some(usage),
                    EngineEvent::Error { message } => me.emit(&id, ChatEvent::Error { message }),
                    EngineEvent::Fail { reason, detail } => {
                        me.emit(&id, ChatEvent::EngineFail { reason, detail });
                    }
                    _ => {}
                }
            }
            let canceled = lock(&me.inner).stop_requested.contains(&id);
            if compacted {
                if let Some(usage) = last_usage {
                    me.emit(&id, ChatEvent::Usage { usage });
                }
                me.emit(&id, ChatEvent::Compacted);
            } else if !canceled {
                me.emit(
                    &id,
                    ChatEvent::Notice {
                        notices: vec![ChatNotice::CompactFailed],
                    },
                );
            }
            {
                let mut inner = lock(&me.inner);
                if let Some(c) = inner.conversations.get_mut(&id) {
                    c.running = false;
                }
                // 다른 끝 정리와 같이 대기 요청도 지운다 — 세션 없이 남은 요청은 카드가 늘 전달 실패로 돈다
                inner.engines.remove(&id);
                inner.pending.remove(&id);
                inner.stop_requested.remove(&id);
            }
            me.emit(
                &id,
                ChatEvent::Done {
                    ok: compacted,
                    canceled,
                },
            );
        }))
    }

    pub fn stop(&self, id: &str) {
        let engine = {
            let mut inner = lock(&self.inner);
            if inner.conversations.get(id).is_some_and(|c| c.running) {
                inner.stop_requested.insert(id.to_string());
            }
            inner.engines.get(id).cloned()
        };
        if let Some(engine) = engine {
            engine.cancel();
        }
    }

    /// 승인 카드의 답 — 기다리는 요청이 아니면 아무 일도 하지 않는다(멈춤·끝에서 늦게 온 답이 쓰이지 않게).
    /// 요청은 기다리는데 세션이 없으면 요청을 남겨 두고 `NoSession` — 화면이 카드를 되살린다
    pub fn answer_permission(
        &self,
        id: &str,
        request_id: &str,
        answer: ChatPermissionAnswer,
    ) -> Answered {
        let engine = {
            let mut inner = lock(&self.inner);
            let Some(engine) = inner.engines.get(id).cloned() else {
                let waiting = inner
                    .pending
                    .get(id)
                    .is_some_and(|w| w.iter().any(|p| p.id == request_id));
                return if waiting {
                    Answered::NoSession
                } else {
                    Answered::Late
                };
            };
            let Some(waiting) = inner.pending.get_mut(id) else {
                return Answered::Late;
            };
            let Some(at) = waiting.iter().position(|p| p.id == request_id) else {
                return Answered::Late;
            };
            let request = waiting.remove(at);
            if answer == ChatPermissionAnswer::Session {
                let rule = session_rule_of(&request.tool, &request.target, request.rule.as_deref());
                inner
                    .session_allowed
                    .entry(id.to_string())
                    .or_default()
                    .push(rule);
            }
            engine
        };
        engine.respond(request_id, answer != ChatPermissionAnswer::Deny);
        Answered::Sent
    }

    /// 화면의 답을 기다리는 승인 요청 — 대화를 다시 열면 카드를 되살린다
    pub fn pending_for(&self, id: &str) -> Option<ChatPermissionRequest> {
        lock(&self.inner)
            .pending
            .get(id)
            .and_then(|w| w.first())
            .map(|p| ChatPermissionRequest {
                id: p.id.clone(),
                tool: p.tool.clone(),
                target: p.target.clone(),
            })
    }

    /// 진행 중이면 취소하고 메모리에서 잊는다 — 저장소 삭제는 부르는 쪽이 함께 한다
    pub fn forget(&self, id: &str) {
        self.stop(id);
        let mut inner = lock(&self.inner);
        inner.conversations.remove(id);
        inner.session_allowed.remove(id);
        inner.pending.remove(id);
    }

    pub fn rename(&self, id: &str, title: &str) {
        if let Some(c) = lock(&self.inner).conversations.get_mut(id) {
            c.title = title.to_string();
        }
    }

    /// 종료 — 진행 중 채팅을 모두 끝낸다
    pub fn cancel_all(&self) {
        let engines: Vec<_> = lock(&self.inner).engines.values().cloned().collect();
        for engine in engines {
            engine.cancel();
        }
    }

    /// 보관함 전환 — 그 보관함의 진행 중 채팅을 끝내고 대화·규칙을 잊는다. 저장은 디스크에 있어 다시 열 때 되살린다
    pub fn leave_vault(&self, vault: &Path) {
        let engines: Vec<_> = {
            let mut inner = lock(&self.inner);
            let ids: Vec<String> = inner
                .conversations
                .iter()
                .filter(|(_, c)| c.vault == vault)
                .map(|(id, _)| id.clone())
                .collect();
            let mut engines = Vec::new();
            for id in ids {
                if let Some(engine) = inner.engines.remove(&id) {
                    engines.push(engine);
                }
                inner.conversations.remove(&id);
                inner.stop_requested.remove(&id);
                inner.session_allowed.remove(&id);
                inner.pending.remove(&id);
            }
            engines
        };
        for engine in engines {
            engine.cancel();
        }
    }
}

/// 답 작업이 패닉하면 대화를 바쁨에서 풀고 화면이 기다리지 않게 실패로 닫는다 — 노트 실행은 제 Drop 이 활동 칸을 놓는다.
/// 패닉 중에만 일한다(정상 끝은 settle 이 정리한다 — 그 뒤 새 질문의 상태를 건드리지 않게)
struct PanicRelease<'a> {
    service: &'a ChatService,
    id: &'a str,
}

impl Drop for PanicRelease<'_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            return;
        }
        {
            let mut inner = lock(&self.service.inner);
            if let Some(c) = inner.conversations.get_mut(self.id) {
                c.running = false;
            }
            inner.engines.remove(self.id);
            inner.stop_requested.remove(self.id);
            inner.pending.remove(self.id);
        }
        self.service.emit(
            self.id,
            ChatEvent::Fail {
                reason: ChatFailReason::RunFailed,
            },
        );
        self.service.emit(
            self.id,
            ChatEvent::Done {
                ok: false,
                canceled: false,
            },
        );
    }
}

/// 한 번 묻기의 문맥 — 이어가려던 세션이 사라졌으면 true 를 돌려 새 세션으로 다시 묻게 한다
struct RunCtx<'a> {
    service: &'a ChatService,
    id: &'a str,
    vault: &'a Path,
    bases: [&'a Path; 2],
    engine: &'a Arc<dyn ChatEngine>,
    assistant: &'a mut ChatMessage,
    done: &'a mut Option<(bool, bool)>,
    /// 이번 답의 노트 실행 — 쓴 도구·쓰려던 경로를 쌓는다
    writer: &'a mut Option<PreparedNote>,
}

impl RunCtx<'_> {
    async fn once(&mut self, job: Job, resuming: bool) -> bool {
        let id = self.id;
        let service = self.service;
        if lock(&service.inner).stop_requested.contains(id) {
            self.engine.cancel();
        }
        let mut events = self.engine.run(job);
        let mut got_output = false;
        let mut resume_failed = false;
        while let Some(event) = events.recv().await {
            match event {
                EngineEvent::Session { id: session } => {
                    if let Some(c) = lock(&service.inner).conversations.get_mut(id) {
                        c.session_id = Some(session.clone());
                    }
                    if let Err(err) = service.store.save_session(self.vault, id, Some(&session)) {
                        eprintln!("[doki] could not save the chat session: {err}");
                    }
                }
                EngineEvent::Usage { usage } => service.emit(id, ChatEvent::Usage { usage }),
                // CLI 가 스스로 줄인 것도 알린다 — 말해 주지 않으면 앞을 잊은 것이 다음 답의 일부처럼 읽힌다
                EngineEvent::Compacted => service.emit(id, ChatEvent::Compacted),
                EngineEvent::Thinking { text } => {
                    self.assistant
                        .thinking
                        .get_or_insert_with(String::new)
                        .push_str(&text);
                    service.emit(id, ChatEvent::Thinking { text });
                }
                EngineEvent::Text { text } => {
                    got_output = true;
                    self.assistant.text.push_str(&text);
                    service.emit(id, ChatEvent::Text { text });
                }
                EngineEvent::Tool { name, target } => {
                    if name == "Read"
                        && let Some(rel) = vault_rel(&target, &self.bases)
                        && doki_wiki::is_vault_doc(&rel)
                        && !self.assistant.refs.contains(&rel)
                    {
                        self.assistant.refs.push(rel);
                    }
                    if let Some(run) = self.writer.as_mut() {
                        run.used(&name);
                    }
                    service.emit(id, ChatEvent::Tool { name, target });
                }
                EngineEvent::Permission {
                    id: request,
                    tool,
                    target,
                    rule,
                } => {
                    let allowed =
                        {
                            let mut inner = lock(&service.inner);
                            let allowed = inner.session_allowed.get(id).is_some_and(|rules| {
                                rules.iter().any(|r| session_allows(r, &tool, &target))
                            });
                            if !allowed {
                                inner.pending.entry(id.to_string()).or_default().push(
                                    PendingRequest {
                                        id: request.clone(),
                                        tool: tool.clone(),
                                        target: target.clone(),
                                        rule,
                                    },
                                );
                            }
                            allowed
                        };
                    if allowed {
                        self.engine.respond(&request, true);
                    } else {
                        service.emit(
                            id,
                            ChatEvent::Permission {
                                id: request,
                                tool,
                                target,
                            },
                        );
                    }
                }
                // 이어가려던 세션이 사라졌을 때만 새 세션으로 다시 묻는다 — 한도·너무 긴 내용은 원인을 그대로 보인다
                EngineEvent::Error { message } => {
                    if resuming && !got_output && session_expired(&message) {
                        resume_failed = true;
                    } else {
                        service.emit(id, ChatEvent::Error { message });
                    }
                }
                EngineEvent::Fail { reason, detail } => {
                    let lost = matches!(
                        reason,
                        FailReason::SessionStartFailed
                            | FailReason::SessionDied
                            | FailReason::Engine
                    ) && session_expired(&detail);
                    if resuming && !got_output && lost {
                        resume_failed = true;
                    } else {
                        service.emit(id, ChatEvent::EngineFail { reason, detail });
                    }
                }
                EngineEvent::Done { ok, canceled } => {
                    if !resume_failed {
                        if canceled && self.assistant.text.is_empty() {
                            self.assistant.text = STOPPED_MARK.to_string();
                        }
                        *self.done = Some((ok, canceled));
                    }
                }
                EngineEvent::FileChange { path } => {
                    if let Some(run) = self.writer.as_mut() {
                        run.saw(&path);
                    }
                }
                // 채팅은 조각을 화면에 흘리지 않는다(pi·opencode 세션은 조각을 내도 여기서 버린다) — 조각은 위키 초안(Profile::Draft)만
                EngineEvent::Phase { .. }
                | EngineEvent::TextDelta { .. }
                | EngineEvent::ThinkingDelta { .. } => {}
            }
        }
        resume_failed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_lost_session_is_retried() {
        assert!(session_expired(
            "No conversation found with session ID: 5f1e2d3c-4290-4abc-8def-0123456789ab"
        ));
        assert!(!session_expired("--resume failed: usage limit reached"));
        assert!(!session_expired("prompt is too long"));
        assert!(!session_expired("boom"));
    }

    #[test]
    fn read_paths_become_vault_relative() {
        let vault = Path::new("/var/v");
        let real = Path::new("/private/var/v");
        assert_eq!(
            vault_rel("/private/var/v/wiki/a.md", &[vault, real]).as_deref(),
            Some("wiki/a.md")
        );
        assert_eq!(vault_rel("/etc/passwd", &[vault, real]), None);
    }

    #[tokio::test]
    async fn a_panicked_answer_frees_the_conversation_and_closes_the_turn() {
        let tmp = tempfile::tempdir().unwrap();
        let seen: Arc<Mutex<Vec<ChatEvent>>> = Arc::default();
        let sink = Arc::clone(&seen);
        let service = ChatService::new(
            ChatStore::new(&tmp.path().join("data")),
            Arc::new(move |_: &str, event| sink.lock().unwrap().push(event)),
        );
        let make: EngineMaker = Arc::new(|_, _| panic!("engine maker broke"));
        let (id, task) = service
            .ask(
                AskInput {
                    vault: tmp.path().join("vault"),
                    question: "q".into(),
                    ..AskInput::default()
                },
                make,
            )
            .unwrap();
        assert!(task.await.unwrap_err().is_panic());
        assert!(!lock(&service.inner).conversations[&id].running);
        assert_eq!(
            seen.lock().unwrap().last(),
            Some(&ChatEvent::Done {
                ok: false,
                canceled: false
            })
        );
    }
}
