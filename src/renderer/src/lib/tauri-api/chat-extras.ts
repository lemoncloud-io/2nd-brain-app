// 채팅 곁일 어댑터(플랜 s33) — 선택 영역 고치기·채팅 답 저장·대화를 위키로·채팅 기본값.
// 프롬프트·저장 규칙은 Rust 가 하고 실패는 종류로 온다 — 문장은 여기서 사전으로(옛 판 main 이 내던 문장과 같은 키)
import type { AppApi } from '../../../../shared/ipc-contract'
import { commands, type InlineEditFailure, type SaveFailure } from '../../../../shared/ipc/bindings'
import { DETAIL_MARK } from '../../../../shared/engine-failure'
import { getT } from '../i18n'
import { toEngineEvent } from './engine'
import { vaultErrorText } from './vault'

const isKind = (e: unknown): e is { kind: string } =>
  typeof e === 'object' &&
  e !== null &&
  'kind' in e &&
  typeof (e as { kind: unknown }).kind === 'string'

export const inlineEditFailureText = (f: InlineEditFailure): string => {
  const t = getT()
  switch (f.kind) {
    case 'no-vault':
      return t.common.noVault
    case 'bad-request':
      return t.mainErrors.badRequest
    case 'other-vault-editing':
      return t.chatService.otherVaultEditing
    case 'other-editing':
      return t.chatService.otherEditing
    case 'no-selection':
      return t.chatService.inline.noSelection
    case 'too-long':
      return t.chatService.inline.tooLong
    case 'no-instruction':
      return t.chatService.inline.noInstruction
    case 'canceled':
      return t.chatService.inline.canceled
    case 'unreadable':
      return t.chatService.inline.unreadable
    case 'cli':
      return vaultErrorText({ code: f.code, detail: f.detail })
    case 'engine': {
      const event = toEngineEvent({ type: 'fail', reason: f.reason, detail: f.detail })
      return event.type === 'error' ? event.message : f.detail
    }
    case 'error':
      return f.message
  }
}

export const saveFailureText = (f: SaveFailure): string => {
  const t = getT()
  switch (f.kind) {
    case 'no-vault':
      return t.common.noVault
    case 'git-missing':
      return vaultErrorText({ code: 'git-missing', detail: '' })
    case 'other-vault':
      return t.clipMain.otherVault
    case 'ingest-running':
      return t.clipMain.ingestRunning
    case 'no-default-branch':
      return t.mainErrors.noDefaultBranch
    case 'not-on-default':
      return f.workBranch
        ? t.mainErrors.draftPending(t.mainErrors.thenSave)
        : t.mainErrors.teamPending(t.mainErrors.thenSave)
    case 'bad-title':
      return t.clipMain.badTitle
    case 'bad-question':
      return t.clipMain.badQuestion
    case 'failed':
      return `${t.mainErrors.saveFailed}${DETAIL_MARK}${f.detail}`
  }
}

const saved = async (
  run: () => Promise<string>
): Promise<{ ok: true; path: string } | { ok: false; reason: string }> => {
  try {
    return { ok: true, path: await run() }
  } catch (e) {
    return {
      ok: false,
      reason: isKind(e)
        ? saveFailureText(e as SaveFailure)
        : `${getT().mainErrors.saveFailed}${DETAIL_MARK}${String(e)}`
    }
  }
}

export const chatExtrasApi = {
  inlineEdit: async (request) => {
    try {
      return { text: await commands.chatInlineEdit(request) }
    } catch (e) {
      return {
        error: isKind(e)
          ? inlineEditFailureText(e as InlineEditFailure)
          : `${getT().mainErrors.badRequest}${DETAIL_MARK}${String(e)}`
      }
    }
  },
  cancelInlineEdit: () => commands.chatInlineEditCancel(),
  saveChatToWiki: (payload) =>
    saved(() =>
      commands.chatSaveToWiki({
        vaultDir: payload.vaultDir ?? null,
        conversationId: payload.conversationId,
        question: payload.question,
        answer: payload.answer,
        source: payload.source ?? null
      })
    ),
  saveChatAnswer: (payload) =>
    saved(() =>
      commands.chatSaveAnswer({
        vaultDir: payload.vaultDir ?? null,
        question: payload.question,
        answer: payload.answer,
        refs: payload.refs
      })
    ),
  getChatDefaults: () => commands.settingsGetChatDefaults(),
  setChatDefaults: (defaults) =>
    commands.settingsSetChatDefaults({
      permissionMode: defaults.permissionMode ?? null,
      userSettings: defaults.userSettings ?? null
    })
} satisfies Pick<
  AppApi,
  | 'inlineEdit'
  | 'cancelInlineEdit'
  | 'saveChatToWiki'
  | 'saveChatAnswer'
  | 'getChatDefaults'
  | 'setChatDefaults'
>
