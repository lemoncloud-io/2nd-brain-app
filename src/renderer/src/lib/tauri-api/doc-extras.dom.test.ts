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

  it('북마크 — 목록은 그대로, 토글은 { bookmarks } 로', async () => {
    replies['vault_list_bookmarks'] = () => ['a.md']
    replies['vault_toggle_bookmark'] = (args) => {
      expect(args).toEqual({ rel: 'b.md' })
      return ['a.md', 'b.md']
    }
    const api = createTauriApi()
    expect(await api.listBookmarks()).toEqual(['a.md'])
    expect(await api.toggleBookmark('b.md')).toEqual({ bookmarks: ['a.md', 'b.md'] })
  })

  it('북마크 거절 — 보관함 밖·깨진 파일·빈 경로·원문 접기', async () => {
    const api = createTauriApi()
    replies['vault_toggle_bookmark'] = fail({
      kind: 'refused',
      why: { kind: 'bookmark-only-vault' }
    })
    expect(await api.toggleBookmark('../x.md')).toEqual({ error: ko.wikiMain.bookmarkOnlyVault })
    replies['vault_toggle_bookmark'] = fail({
      kind: 'refused',
      why: { kind: 'bookmarks-unreadable' }
    })
    expect(await api.toggleBookmark('a.md')).toEqual({ error: ko.vaultMain.bookmarksUnreadable })
    replies['vault_toggle_bookmark'] = fail({ kind: 'bad-path' })
    expect(await api.toggleBookmark('')).toEqual({ error: ko.mainErrors.badPath })
    replies['vault_toggle_bookmark'] = fail({ kind: 'no-vault' })
    expect(await api.toggleBookmark('a.md')).toEqual({ error: ko.common.noVault })
    replies['vault_toggle_bookmark'] = fail({ kind: 'failed', detail: 'EACCES' })
    expect(await api.toggleBookmark('a.md')).toEqual({
      error: `${ko.wikiMain.bookmarkFailed}${DETAIL_MARK}EACCES`
    })
  })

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

  const note = (rel: string, props: Record<string, unknown>): Record<string, unknown> => ({
    rel,
    basename: rel.slice(rel.lastIndexOf('/') + 1).replace(/\.md$/, ''),
    folder: rel.includes('/') ? rel.slice(0, rel.lastIndexOf('/')) : '',
    props: { tags: [], ...props },
    mtimeMs: 1,
    size: 1
  })

  it('Base — Rust 가 준 원문·노트로 화면 쪽 계산을 돌린다', async () => {
    replies['vault_read_base'] = (args) => {
      expect(args).toEqual({ rel: 'p.base' })
      return {
        text: 'filters:\n  and:\n    - status != "done"\nviews:\n  - type: table\n    name: Active\n    order:\n      - file.name\n      - status\n',
        notes: [
          note('projects/a/README.md', { status: 'active' }),
          note('projects/b/README.md', { status: 'done' })
        ]
      }
    }
    const table = await createTauriApi().readBase('p.base')
    expect(table.error).toBeUndefined()
    expect(table.views[0]!.rows).toEqual([
      {
        rel: 'projects/a/README.md',
        cells: [{ text: 'README', rel: 'projects/a/README.md' }, { text: 'active' }]
      }
    ])
    expect(table.truncated).toBeUndefined()
  })

  it('Base — 잘렸으면 seen·total 을 같이 돌려주고, 깨진 .base 는 안내로', async () => {
    replies['vault_read_base'] = () => ({
      text: 'views:\n  - type: table\n',
      notes: [],
      truncated: { seen: 3, total: 9 }
    })
    const api = createTauriApi()
    expect((await api.readBase('p.base')).truncated).toEqual({ seen: 3, total: 9 })
    replies['vault_read_base'] = () => ({ text: 'views: [\n  - nope', notes: [] })
    const broken = await api.readBase('p.base')
    expect(broken.views).toEqual([])
    expect(broken.error).toBeTruthy()
  })

  it('Base 거절 — .base 아님·없는 파일·보관함 없음', async () => {
    const api = createTauriApi()
    replies['vault_read_base'] = fail({ kind: 'refused', why: { kind: 'base-invalid' } })
    expect(await api.readBase('a.md')).toEqual({ views: [], error: ko.vaultMain.baseInvalid })
    replies['vault_read_base'] = fail({ kind: 'refused', why: { kind: 'base-missing' } })
    expect(await api.readBase('a.base')).toEqual({ views: [], error: ko.vaultMain.baseMissing })
    replies['vault_read_base'] = fail({ kind: 'no-vault' })
    expect(await api.readBase('a.base')).toEqual({ views: [], error: ko.common.noVault })
  })
})
