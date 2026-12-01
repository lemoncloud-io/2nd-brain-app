// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { DETAIL_MARK } from '../../../../shared/engine-failure'
import { messages } from '../../../../shared/i18n'
import { createTauriApi } from './index'

const ko = messages('ko')
type Reply = (args: Record<string, unknown>) => unknown

describe('Tauri 문서 곁기능 어댑터', () => {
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

  const fail = (failure: Record<string, unknown>): Reply => {
    return () => {
      throw failure
    }
  }

  it('첨부 — 바이트를 base64 로 싣고 { rel } 로 돌려준다(큰 파일도 조각내 만든다)', async () => {
    const bytes = new Uint8Array(70000).map((_, i) => i % 251)
    replies['wiki_save_attachment'] = (args) => {
      expect(args['name']).toBe('도식.png')
      const decoded = Uint8Array.from(atob(args['data'] as string), (c) => c.charCodeAt(0))
      expect(decoded).toEqual(bytes)
      return 'attachments/도식.png'
    }
    const api = createTauriApi()
    expect(await api.saveAttachment('도식.png', bytes)).toEqual({ rel: 'attachments/도식.png' })
  })

  it('첨부 거절 — 빈 파일·20MB 초과·실패 원문', async () => {
    const api = createTauriApi()
    const bytes = new Uint8Array([1])
    replies['wiki_save_attachment'] = fail({ kind: 'refused', why: { kind: 'attach-empty' } })
    expect(await api.saveAttachment('a.png', bytes)).toEqual({ error: ko.vaultMain.emptyFile })
    replies['wiki_save_attachment'] = fail({ kind: 'refused', why: { kind: 'attach-too-big' } })
    expect(await api.saveAttachment('a.png', bytes)).toEqual({ error: ko.vaultMain.attachTooBig })
    replies['wiki_save_attachment'] = fail({ kind: 'bad-request' })
    expect(await api.saveAttachment('a.png', bytes)).toEqual({ error: ko.mainErrors.badRequest })
    replies['wiki_save_attachment'] = fail({ kind: 'failed', detail: 'disk full' })
    expect(await api.saveAttachment('a.png', bytes)).toEqual({
      error: `${ko.wikiMain.attachFailed}${DETAIL_MARK}disk full`
    })
  })

  it('템플릿·체크박스 수는 Rust 답 그대로', async () => {
    replies['wiki_list_templates'] = () => [{ rel: 'templates/a.md', name: 'a' }]
    replies['wiki_checkbox_counts'] = (args) => {
      expect(args).toEqual({ rels: ['p.md'] })
      return { 'p.md': { done: 1, total: 2 } }
    }
    const api = createTauriApi()
    expect(await api.listTemplates()).toEqual([{ rel: 'templates/a.md', name: 'a' }])
    expect(await api.checkboxCounts(['p.md'])).toEqual({ 'p.md': { done: 1, total: 2 } })
  })
})
