// 채팅 도메인 어댑터 — 질문·멈춤·`/` 목록·압축·다시 답하기·승인 답·대화 목록·진행 이벤트(플랜 s15).
// Rust 는 알림·실패를 종류로 주고, 화면 문장은 여기서 사전으로 만든다(Electron 판 main 이 내던 문장과 같은 키).
// 변경 카드·읽기 전용 알림은 note.ts 가 문장으로 바꾼다. 선택 영역 고치기·위키로 저장은 그 일을 옮기는 슬라이스(s18)가 붙인다
import type {
  AppApi,
  ChatAskContext,
  ChatEvent,
  ChatImage,
  ChatSummary
} from '../../../../shared/ipc-contract'
import { APP_EVENTS } from './events'
import {
  commands,
  type ChatAskContext_Deserialize,
  type ChatEvent_Serialize,
  type ChatFailReason,
  type ChatFailure,
  type ChatNotice,
  type ChatSummary as RustChatSummary
} from '../../../../shared/ipc/bindings'
import { layeredFailure } from '../../../../shared/engine-failure'
import { getT } from '../i18n'
import { subscribe } from './core'
import { toEngineEvent } from './engine'
import { readonlyText, toChangeSet, toChatMessage } from './note'
import { vaultErrorText } from './vault'

/** 채팅 명령이 거절한 이유 → 화면 문장 */
export const chatFailureText = (f: ChatFailure): string => {
  const t = getT()
  const chat = t.chatService
  switch (f.kind) {
    case 'no-vault':
      return t.common.noVault
    case 'no-conversation':
      return chat.noConversation
    case 'busy':
      return chat.busy
    case 'nothing-to-regenerate':
      return chat.nothingToRegenerate
    case 'files-remain':
      return chat.filesRemain
    case 'nothing-to-compact':
      return chat.nothingToCompact
    case 'save-failed':
      return chat.saveFailed
    case 'cli':
      return vaultErrorText({ code: f.code, detail: f.detail })
  }
}

const noticeText = (notice: ChatNotice): string => {
  const chat = getT().chatService
  switch (notice) {
    case 'resume-failed':
      return chat.resumeFailed
    case 'kept-previous':
      return chat.keptPrevious
    case 'compact-failed':
      return chat.compactFailed
    case 'readonly-generic':
      return readonlyText('generic')
    case 'readonly-wiki-busy':
      return readonlyText('wiki-busy')
    case 'readonly-note-busy':
      return readonlyText('note-busy')
    case 'readonly-stuck':
      return readonlyText('stuck')
    case 'readonly-no-git':
      return readonlyText('no-git')
    case 'readonly-read-failed':
      return readonlyText('read-failed')
    case 'readonly-save-failed':
      return readonlyText('save-failed')
  }
}

const failText = (reason: ChatFailReason): string => {
  const chat = getT().chatService
  switch (reason) {
    case 'run-failed':
      return chat.runFailed
    case 'run-failed-retry':
      return chat.runFailedRetry
    case 'save-failed':
      return chat.saveFailed
    case 'files-unchecked':
      return chat.filesUnchecked
  }
}

/** Rust 채팅 이벤트 → AppApi 모양. 알림은 화면의 알림 자리 하나에 맞게 한 줄로 잇는다 */
export const toChatEvent = (e: ChatEvent_Serialize): ChatEvent => {
  switch (e.type) {
    case 'notice':
      return { type: 'notice', text: e.notices.map(noticeText).join(' · ') }
    // 엔진이 실패한 턴의 원문 — 옛 판처럼 사용자 문장 + 칸막이 + 원문
    case 'error':
      return { type: 'error', message: layeredFailure(e.message) }
    case 'engine-fail': {
      const event = toEngineEvent({ type: 'fail', reason: e.reason, detail: e.detail })
      return { type: 'error', message: event.type === 'error' ? event.message : e.detail }
    }
    case 'fail':
      return { type: 'error', message: failText(e.reason) }
    case 'changes':
      return { type: 'changes', changes: toChangeSet(e.changes) }
    default:
      return e
  }
}

const toSummary = (c: RustChatSummary): ChatSummary => ({ ...c, updatedAt: c.updatedAt ?? 0 })

/** 화면이 보낸 붙인 것 — 그림 형식은 Rust 가 다시 거른다 */
const toContext = (context?: ChatAskContext): ChatAskContext_Deserialize | null =>
  context === undefined
    ? null
    : {
        images: context.images?.map((i: ChatImage) => ({ mediaType: i.mediaType, data: i.data })),
        mentions: context.mentions,
        permissionMode: context.permissionMode
      }

type ChatEventPayload = { conversationId: string; event: ChatEvent_Serialize }

export const chatApi = {
  askChat: async (question, conversationId, context) => {
    const outcome = await commands.chatAsk(question, conversationId ?? null, toContext(context))
    return outcome.status === 'started'
      ? { conversationId: outcome.conversationId }
      : { error: chatFailureText(outcome.reason) }
  },
  stopChat: (conversationId) => commands.chatStop(conversationId),
  listChatSkills: async () => {
    const outcome = await commands.chatSkills()
    return outcome.status === 'ready' ? outcome.skills : { error: chatFailureText(outcome.reason) }
  },
  compactChat: async (conversationId) => {
    const outcome = await commands.chatCompact(conversationId)
    return outcome.status === 'ok'
      ? { ok: true as const }
      : { error: chatFailureText(outcome.reason) }
  },
  regenerateChat: async (conversationId, context) => {
    const outcome = await commands.chatRegenerate(conversationId, toContext(context))
    return outcome.status === 'ok'
      ? { ok: true as const }
      : { error: chatFailureText(outcome.reason) }
  },
  // 전달하지 못하면 CommandError 로 거절된다 — 화면이 카드를 되살리고 toUserError 가 문장으로 바꾼다
  answerChatPermission: async (conversationId, requestId, answer) => {
    await commands.chatAnswerPermission(conversationId, requestId, answer)
  },
  listChats: async () => (await commands.chatList()).map(toSummary),
  loadChat: async (conversationId) => {
    const loaded = await commands.chatLoad(conversationId)
    if (loaded === null) return null
    const messages = loaded.messages.map(toChatMessage)
    return loaded.permission === null ? { messages } : { messages, permission: loaded.permission }
  },
  renameChat: (conversationId, title) => commands.chatRename(conversationId, title),
  removeChat: (conversationId) => commands.chatRemove(conversationId),
  onChatEvent: (listener) =>
    subscribe<ChatEventPayload>(APP_EVENTS.chatEvent, (p) =>
      listener(p.conversationId, toChatEvent(p.event))
    )
} satisfies Pick<
  AppApi,
  | 'askChat'
  | 'stopChat'
  | 'listChatSkills'
  | 'compactChat'
  | 'regenerateChat'
  | 'answerChatPermission'
  | 'listChats'
  | 'loadChat'
  | 'renameChat'
  | 'removeChat'
  | 'onChatEvent'
>
