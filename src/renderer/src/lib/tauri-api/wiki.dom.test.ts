// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { DETAIL_MARK } from '../../../../shared/engine-failure'
import { messages } from '../../../../shared/i18n'
import { createTauriApi } from './index'

const ko = messages('ko')
type Reply = (args: Record<string, unknown>) => unknown

describe('Tauri 위키 목록·검색 어댑터', () => {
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

  const entry = {
    rel: 'wiki/a.md',
    slug: 'a',
    title: '가',
    frontmatter: null,
    links: [],
    mtimeMs: 1,
    size: 2
  }

  it('위키 목록 — 맨 위 속성 오류 종류를 옛 판 문장으로', async () => {
    replies['wiki_list_pages'] = () => [
      entry,
      { ...entry, rel: 'wiki/b.md', frontmatterError: { kind: 'not-map' } },
      { ...entry, rel: 'wiki/c.md', frontmatterError: { kind: 'invalid', message: 'bad yaml' } }
    ]
    expect(await createTauriApi().listWikiPages()).toEqual([
      entry,
      { ...entry, rel: 'wiki/b.md', frontmatterError: ko.wiki.frontmatterNotMap },
      { ...entry, rel: 'wiki/c.md', frontmatterError: 'bad yaml' }
    ])
  })

  it('검색 — limit 은 양수만 내림해 보내고 아니면 null(Rust 기본 20)', async () => {
    const seen: unknown[] = []
    replies['search_wiki'] = (args) => {
      seen.push(args)
      return [{ rel: 'wiki/a.md', title: '가', score: 1.5, snippet: '…' }]
    }
    const api = createTauriApi()
    expect(await api.searchWiki('지식', 3.7)).toEqual([
      { rel: 'wiki/a.md', title: '가', score: 1.5, snippet: '…' }
    ])
    await api.searchWiki('지식')
    await api.searchWiki('지식', 0)
    await api.searchWiki('지식', Number.NaN)
    expect(await api.searchWiki('지식', 0.5)).toEqual([])
    expect(seen).toEqual([
      { query: '지식', limit: 3 },
      { query: '지식', limit: null },
      { query: '지식', limit: null },
      { query: '지식', limit: null },
      { query: '지식', limit: null }
    ])
  })

  it('문서 목록·태그는 그대로, 실패는 사전 문장 + 원문', async () => {
    replies['vault_list_docs'] = () => [{ rel: 'wiki/a.md', title: '가' }]
    replies['wiki_list_tags'] = () => [{ tag: 'x', count: 1, rels: ['wiki/a.md'] }]
    const api = createTauriApi()
    expect(await api.listVaultDocs()).toEqual([{ rel: 'wiki/a.md', title: '가' }])
    expect(await api.listTags()).toEqual([{ tag: 'x', count: 1, rels: ['wiki/a.md'] }])
    const fail =
      (code: string): Reply =>
      () => {
        throw { code, detail: 'EACCES' }
      }
    replies['vault_list_docs'] = fail('docs-failed')
    replies['wiki_list_tags'] = fail('tags-failed')
    replies['wiki_list_pages'] = fail('list-failed')
    replies['search_wiki'] = fail('search-failed')
    expect(await api.listVaultDocs()).toEqual({
      error: `${ko.wikiMain.docsFailed}${DETAIL_MARK}EACCES`
    })
    expect(await api.listTags()).toEqual({ error: `${ko.wikiMain.tagsFailed}${DETAIL_MARK}EACCES` })
    expect(await api.listWikiPages()).toEqual({
      error: `${ko.wikiMain.listFailed}${DETAIL_MARK}EACCES`
    })
    expect(await api.searchWiki('x')).toEqual({
      error: `${ko.wikiMain.searchFailed}${DETAIL_MARK}EACCES`
    })
    replies['search_wiki'] = () => {
      throw { code: 'no-vault', detail: '' }
    }
    expect(await api.searchWiki('x')).toEqual({ error: ko.common.noVault })
  })
  it('점검 — 구조 문구와 검증 불가 사유는 사전에서, 그래프 입력·언급은 그대로', async () => {
    replies['wiki_lint'] = () => ({
      structure: [
        { kind: 'broken-link', rel: 'wiki/a.md', line: 3, target: 'x' },
        { kind: 'orphan', rel: 'wiki/b.md' },
        { kind: 'no-outlinks', rel: 'wiki/b.md' }
      ],
      verify: { status: 'unavailable', expected: ['wiki', 'raw'] }
    })
    expect(await createTauriApi().lintWiki()).toEqual({
      structure: [
        { kind: 'broken-link', rel: 'wiki/a.md', line: 3, target: 'x' },
        { kind: 'orphan', rel: 'wiki/b.md', message: ko.wiki.orphan },
        { kind: 'no-outlinks', rel: 'wiki/b.md', message: ko.wiki.noOutlinks }
      ],
      verify: { status: 'unavailable', reason: ko.engineMain.notVaultFolder('wiki, raw') }
    })
    replies['wiki_lint'] = () => ({ structure: [], verify: { status: 'fail', defects: ['d'] } })
    expect(await createTauriApi().lintWiki()).toEqual({
      structure: [],
      verify: { status: 'fail', defects: ['d'] }
    })
    const graphPage = { rel: 'wiki/a.md', slug: 'a', frontmatter: null, links: [] }
    replies['wiki_list_graph_pages'] = () => [graphPage]
    expect(await createTauriApi().listGraphPages()).toEqual([graphPage])
    const mention = { rel: 'wiki/b.md', title: 'b', line: 0, term: '가', snippet: '가' }
    replies['wiki_unlinked_mentions'] = (args) => {
      expect(args).toEqual({ rel: 'wiki/a.md' })
      return [mention]
    }
    expect(await createTauriApi().unlinkedMentions('wiki/a.md')).toEqual([mention])
    replies['wiki_list_graph_pages'] = () => {
      throw { code: 'graph-failed', detail: 'EACCES' }
    }
    expect(await createTauriApi().listGraphPages()).toEqual({
      error: `${ko.wikiMain.graphFailed}${DETAIL_MARK}EACCES`
    })
    replies['wiki_unlinked_mentions'] = () => {
      throw { code: 'mentions-failed', detail: 'EACCES' }
    }
    expect(await createTauriApi().unlinkedMentions('wiki/a.md')).toEqual({
      error: `${ko.wikiMain.mentionsFailed}${DETAIL_MARK}EACCES`
    })
  })
})
