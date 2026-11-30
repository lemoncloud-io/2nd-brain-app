// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { messages } from '../../../../shared/i18n'
import { createTauriApi } from './index'
import { toChatEvent } from './chat'
import { blockedText } from './note'

const ko = messages('ko')
type Reply = (args: Record<string, unknown>) => unknown

const CONV = '00000000-0000-4000-8000-000000000001'
const RUN = '00000000-0000-4000-8000-000000000002'
const card = {
  id: RUN,
  files: [{ rel: 'outputs/a.md', kind: 'created', tracked: true, afterHash: 'h', state: null }],
  blocked: [
    { kind: 'denied', rel: 'wiki/x.md' },
    { kind: 'not-committed' },
    { kind: 'legacy', text: '옛 문장' }
  ],
  interrupted: null,
  undone: true,
  pruned: null
}

describe('Tauri 노트 쓰기 어댑터', () => {
  let replies: Record<string, Reply>
  let seen: Record<string, unknown>[]

  beforeEach(() => {
    replies = {}
    seen = []
    mockIPC((cmd, args) => {
      const reply = replies[cmd]
      if (!reply) throw new Error(`unexpected ${cmd}`)
      seen.push((args ?? {}) as Record<string, unknown>)
      return reply((args ?? {}) as Record<string, unknown>)
    })
  })

  afterEach(() => clearMocks())

  it('변경 카드 — 막은 것은 사전 문장, 빈 칸은 싣지 않는다', () => {
    const event = toChatEvent({ type: 'changes', changes: card } as never)
    expect(event).toEqual({
      type: 'changes',
      changes: {
        id: RUN,
        files: [{ rel: 'outputs/a.md', kind: 'created', tracked: true, afterHash: 'h' }],
        blocked: [
          ko.noteRun.blocked.denied('wiki/x.md'),
          ko.noteRun.blocked.notCommitted,
          '옛 문장'
        ],
        undone: true
      }
    })
    expect(blockedText({ kind: 'outside', path: '/tmp/x' })).toBe(
      ko.noteRun.blocked.outside('/tmp/x')
    )
  })

  it('읽기 전용 알림·쓴 파일 확인 실패 — 옛 판 문장', () => {
    expect(
      toChatEvent({ type: 'notice', notices: ['readonly-wiki-busy', 'resume-failed'] })
    ).toEqual({
      type: 'notice',
      text: `${ko.noteRun.wikiBusy} · ${ko.chatService.resumeFailed}`
    })
    expect(toChatEvent({ type: 'notice', notices: ['readonly-generic'] })).toEqual({
      type: 'notice',
      text: ko.noteRun.readOnly(ko.vaultMain.readOnlyFolder)
    })
    expect(toChatEvent({ type: 'fail', reason: 'files-unchecked' })).toEqual({
      type: 'error',
      message: ko.chatService.filesUnchecked
    })
  })

  it('되돌리기 — 성공은 바뀐 카드, 거절은 사유 문장, 명령 오류는 오류 문장', async () => {
    const api = createTauriApi()
    replies['chat_undo_changes'] = () => ({ status: 'done', changes: card })
    const done = await api.undoNoteChange(CONV, RUN)
    expect(done.ok && done.changes.blocked).toHaveLength(3)
    expect(seen[0]).toEqual({ conversationId: CONV, changeId: RUN })
    replies['chat_undo_changes'] = () => ({ status: 'failed', reason: 'busy' })
    expect(await api.undoNoteChange(CONV, RUN)).toEqual({ ok: false, reason: ko.noteRun.undoBusy })
    replies['chat_undo_changes'] = () => {
      throw { code: 'no-vault', detail: '' }
    }
    expect(await api.undoNoteChange(CONV, RUN)).toEqual({ ok: false, reason: ko.common.noVault })
  })

  it('고친 곳 검토·하나 되돌리기 — 준비된 것은 그대로, 막힌 것은 문장', async () => {
    const api = createTauriApi()
    const hunks = [{ line: 1, removed: ['a'], added: ['A'] }]
    replies['chat_review_change'] = () => ({ status: 'ready', hunks, hash: 'h' })
    expect(await api.changeReview(CONV, RUN, 'outputs/a.md')).toEqual({ hunks, hash: 'h' })
    replies['chat_review_change'] = () => ({ status: 'unavailable', reason: 'edited' })
    expect(await api.changeReview(CONV, RUN, 'outputs/a.md')).toEqual({
      unavailable: ko.noteRun.reviewEdited
    })
    replies['chat_reject_hunk'] = () => ({ status: 'failed', reason: 'moved' })
    expect(await api.rejectChangeHunk(CONV, RUN, 'outputs/a.md', 0, 'h')).toEqual({
      ok: false,
      reason: ko.noteRun.reviewMoved
    })
    expect(seen.at(-1)).toEqual({
      conversationId: CONV,
      changeId: RUN,
      rel: 'outputs/a.md',
      index: 0,
      hash: 'h'
    })
  })

  it('바뀐 곳 — 기준 시점을 Rust 모양으로, 못 보이는 이유는 문장', async () => {
    const api = createTauriApi()
    replies['chat_doc_changes'] = () => ({ status: 'ready', added: [], removed: [], hash: 'h' })
    await api.docChanges('wiki/a.md', { change: RUN })
    await api.docChanges('wiki/a.md', 'today')
    expect(seen.map((s) => s.since)).toEqual([{ kind: 'change', id: RUN }, { kind: 'today' }])
    replies['chat_doc_changes'] = () => ({ status: 'unavailable', reason: 'changed-midway' })
    expect(await api.docChanges('wiki/a.md', 'yesterday')).toEqual({
      unavailable: ko.wiki.changedMidway
    })
    replies['chat_doc_changes'] = () => ({ status: 'unavailable', reason: 'no-base-today' })
    expect(await api.docChanges('wiki/a.md', 'today')).toEqual({
      unavailable: ko.noteRun.changes.noBaseToday
    })
  })
})
