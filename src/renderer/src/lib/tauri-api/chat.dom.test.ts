// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { messages } from '../../../../shared/i18n'
import { DETAIL_MARK } from '../../../../shared/engine-failure'
import { createTauriApi } from './index'
import { chatFailureText, toChatEvent } from './chat'

const ko = messages('ko')
type Reply = (args: Record<string, unknown>) => unknown

const ID = '00000000-0000-4000-8000-000000000001'

describe('Tauri 채팅 어댑터', () => {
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

  it('질문 — 붙인 것을 넘기고, 시작은 대화 id, 거절은 사전 문장', async () => {
    const seen: Record<string, unknown>[] = []
    replies['chat_ask'] = (args) => {
      seen.push(args)
      return { status: 'started', conversationId: ID }
    }
    const api = createTauriApi()
    expect(
      await api.askChat('q', undefined, {
        mentions: ['wiki/a.md'],
        permissionMode: 'edits',
        images: [{ mediaType: 'image/png', data: 'AAAA' }]
      })
    ).toEqual({ conversationId: ID })
    expect(seen[0]).toEqual({
      question: 'q',
      conversationId: null,
      context: {
        mentions: ['wiki/a.md'],
        permissionMode: 'edits',
        images: [{ mediaType: 'image/png', data: 'AAAA' }]
      }
    })
    replies['chat_ask'] = () => ({ status: 'failed', reason: { kind: 'busy' } })
    expect(await api.askChat('q', ID)).toEqual({ error: ko.chatService.busy })
  })

  it('거절 사유마다 옛 판 문장 — AI 프로그램 문제는 명령 오류 문장', () => {
    expect(chatFailureText({ kind: 'no-vault' })).toBe(ko.common.noVault)
    expect(chatFailureText({ kind: 'nothing-to-compact' })).toBe(ko.chatService.nothingToCompact)
    expect(chatFailureText({ kind: 'files-remain' })).toBe(ko.chatService.filesRemain)
    expect(chatFailureText({ kind: 'cli', code: 'login-needed', detail: 'Claude' })).toContain(
      'Claude'
    )
  })

  it('목록·불러오기 — 기다리는 승인 카드는 있을 때만 싣는다', async () => {
    replies['chat_list'] = () => [{ id: ID, title: 't', updatedAt: null }]
    replies['chat_load'] = () => ({
      messages: [{ role: 'user', text: 'q', refs: [] }],
      permission: null
    })
    const api = createTauriApi()
    expect(await api.listChats()).toEqual([{ id: ID, title: 't', updatedAt: 0 }])
    expect(await api.loadChat(ID)).toEqual({ messages: [{ role: 'user', text: 'q', refs: [] }] })
    const card = { id: 'perm-1', tool: 'Write', target: 'notes/a.md' }
    replies['chat_load'] = () => ({ messages: [], permission: card })
    expect(await api.loadChat(ID)).toEqual({ messages: [], permission: card })
    replies['chat_skills'] = () => ({ status: 'ready', skills: [{ name: 'vault-reach' }] })
    expect(await api.listChatSkills()).toEqual([{ name: 'vault-reach' }])
  })

  it('이벤트 — 알림은 한 줄로, 실패 종류는 옛 판 문장 + 접은 원문', () => {
    expect(toChatEvent({ type: 'notice', notices: ['resume-failed', 'kept-previous'] })).toEqual({
      type: 'notice',
      text: `${ko.chatService.resumeFailed} · ${ko.chatService.keptPrevious}`
    })
    expect(toChatEvent({ type: 'fail', reason: 'save-failed' })).toEqual({
      type: 'error',
      message: ko.chatService.saveFailed
    })
    expect(
      toChatEvent({ type: 'engine-fail', reason: 'session-died', detail: 'fake claude crashed' })
    ).toEqual({
      type: 'error',
      message: `${ko.chatSession.died}${DETAIL_MARK}fake claude crashed`
    })
    expect(
      toChatEvent({
        type: 'engine-fail',
        reason: 'codex-update-required',
        detail: "error: unrecognized subcommand 'app-server'"
      })
    ).toEqual({
      type: 'error',
      message: `${ko.chatSession.codexUpdateRequired}${DETAIL_MARK}error: unrecognized subcommand 'app-server'`
    })
    expect(toChatEvent({ type: 'engine-fail', reason: 'session-busy', detail: '' })).toEqual({
      type: 'error',
      message: ko.chatSession.busy
    })
    const raw = toChatEvent({ type: 'error', message: 'usage limit reached' })
    expect(raw.type === 'error' && raw.message.includes('usage limit reached')).toBe(true)
    expect(toChatEvent({ type: 'text', text: 'hi' })).toEqual({ type: 'text', text: 'hi' })
  })
})
