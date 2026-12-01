// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { messages } from '../../../../shared/i18n'
import { DETAIL_MARK } from '../../../../shared/engine-failure'
import { createTauriApi } from './index'

const ko = messages('ko')
type Reply = (args: Record<string, unknown>) => unknown

describe('Tauri 채팅 곁일 어댑터', () => {
  let replies: Record<string, Reply>

  beforeEach(() => {
    replies = {}
    mockIPC((cmd, args) => {
      const reply = replies[cmd]
      if (!reply) throw new Error(`unexpected ${cmd}`)
      return reply((args ?? {}) as Record<string, unknown>)
    })
  })

  afterEach(() => clearMocks())

  const request = {
    rel: 'wiki/a.md',
    before: '앞',
    selection: '글',
    after: '뒤',
    instruction: '고쳐'
  }

  it('선택 영역 고치기 — 제안 글은 text 로, 실패 종류는 사전 문장으로', async () => {
    const api = createTauriApi()
    replies['chat_inline_edit'] = (args) => {
      expect(args).toEqual({ request })
      return '고친 글'
    }
    expect(await api.inlineEdit(request)).toEqual({ text: '고친 글' })

    const fail = (error: unknown): void => {
      replies['chat_inline_edit'] = () => Promise.reject(error)
    }
    const cases: [unknown, string][] = [
      [{ kind: 'no-vault' }, ko.common.noVault],
      [{ kind: 'bad-request' }, ko.mainErrors.badRequest],
      [{ kind: 'other-vault-editing' }, ko.chatService.otherVaultEditing],
      [{ kind: 'other-editing' }, ko.chatService.otherEditing],
      [{ kind: 'no-selection' }, ko.chatService.inline.noSelection],
      [{ kind: 'too-long' }, ko.chatService.inline.tooLong],
      [{ kind: 'no-instruction' }, ko.chatService.inline.noInstruction],
      [{ kind: 'canceled' }, ko.chatService.inline.canceled],
      [{ kind: 'unreadable' }, ko.chatService.inline.unreadable],
      [{ kind: 'error', message: '엔진 원문' }, '엔진 원문']
    ]
    for (const [error, text] of cases) {
      fail(error)
      expect(await api.inlineEdit(request)).toEqual({ error: text })
    }
  })

  it('고치기 멈추기와 채팅 기본값은 그대로 넘긴다', async () => {
    const api = createTauriApi()
    let canceled = 0
    replies['chat_inline_edit_cancel'] = () => {
      canceled += 1
      return null
    }
    await api.cancelInlineEdit()
    expect(canceled).toBe(1)

    replies['settings_get_chat_defaults'] = () => ({ permissionMode: 'ask', userSettings: true })
    expect(await api.getChatDefaults()).toEqual({ permissionMode: 'ask', userSettings: true })
    replies['settings_set_chat_defaults'] = (args) => {
      expect(args).toEqual({ patch: { permissionMode: 'edits', userSettings: null } })
      return { permissionMode: 'edits', userSettings: true }
    }
    expect(await api.setChatDefaults({ permissionMode: 'edits' })).toEqual({
      permissionMode: 'edits',
      userSettings: true
    })
  })

  it('답 저장·대화 저장 — 만든 경로, 거절은 사전 문장', async () => {
    const api = createTauriApi()
    replies['chat_save_answer'] = (args) => {
      expect(args).toEqual({
        payload: { vaultDir: null, question: 'q', answer: 'a', refs: ['wiki/a.md'] }
      })
      return '/v/outputs/x.md'
    }
    expect(await api.saveChatAnswer({ question: 'q', answer: 'a', refs: ['wiki/a.md'] })).toEqual({
      ok: true,
      path: '/v/outputs/x.md'
    })
    replies['chat_save_to_wiki'] = (args) => {
      expect(args).toEqual({
        payload: { vaultDir: '/v', conversationId: 'c', question: 'q', answer: 'a', source: null }
      })
      return '/v/Clippings/x.md'
    }
    expect(
      await api.saveChatToWiki({ vaultDir: '/v', conversationId: 'c', question: 'q', answer: 'a' })
    ).toEqual({ ok: true, path: '/v/Clippings/x.md' })

    const payload = { question: 'q', answer: 'a', refs: [] }
    const cases: [unknown, string][] = [
      [{ kind: 'no-vault' }, ko.common.noVault],
      [{ kind: 'other-vault' }, ko.clipMain.otherVault],
      [{ kind: 'ingest-running' }, ko.clipMain.ingestRunning],
      [{ kind: 'no-default-branch' }, ko.mainErrors.noDefaultBranch],
      [
        { kind: 'not-on-default', workBranch: true },
        ko.mainErrors.draftPending(ko.mainErrors.thenSave)
      ],
      [
        { kind: 'not-on-default', workBranch: false },
        ko.mainErrors.teamPending(ko.mainErrors.thenSave)
      ],
      [{ kind: 'bad-title' }, ko.clipMain.badTitle],
      [{ kind: 'bad-question' }, ko.clipMain.badQuestion],
      [{ kind: 'failed', detail: 'EACCES' }, `${ko.mainErrors.saveFailed}${DETAIL_MARK}EACCES`]
    ]
    for (const [error, reason] of cases) {
      replies['chat_save_answer'] = () => Promise.reject(error)
      expect(await api.saveChatAnswer(payload)).toEqual({ ok: false, reason })
    }
  })
})
