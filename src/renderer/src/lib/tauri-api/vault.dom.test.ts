// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { emit } from '@tauri-apps/api/event'
import { vaultUrl, vaultUrlPath } from '../../../../shared/vault-file-types'
import { DETAIL_MARK } from '../../../../shared/engine-failure'
import { messages } from '../../../../shared/i18n'
import { createTauriApi } from './index'

const ko = messages('ko')
type Reply = (args: Record<string, unknown>) => unknown

describe('Tauri 보관함 어댑터', () => {
  let replies: Record<string, Reply>

  beforeEach(() => {
    replies = {}
    mockIPC(
      (cmd, args) => {
        const reply = replies[cmd]
        if (!reply) throw new Error(`unexpected ${cmd}`)
        return reply((args ?? {}) as Record<string, unknown>)
      },
      { shouldMockEvents: true }
    )
  })

  afterEach(() => {
    clearMocks()
    delete window.__DOKI_BOOT__
  })

  const status = {
    vaultDir: '/v',
    valid: true,
    missing: [],
    kind: 'full',
    recentVaults: ['/v'],
    error: null
  }

  it('보관함 상태를 AppApi 모양으로 — 빈 칸은 빼고 열기 실패는 사전 문장으로', async () => {
    replies['vault_get_status'] = () => status
    expect(await createTauriApi().getVaultStatus()).toEqual({
      vaultDir: '/v',
      valid: true,
      missing: [],
      kind: 'full',
      recentVaults: ['/v']
    })
    replies['vault_open'] = () => ({
      ...status,
      error: { code: 'not-vault', dir: '/x', missing: ['wiki', 'raw'] }
    })
    expect((await createTauriApi().openVault()).error).toBe(ko.vaultMain.notVault('wiki·raw', '/x'))
    replies['vault_open_recent'] = (args) => {
      expect(args).toEqual({ dir: '/elsewhere' })
      return { ...status, error: { code: 'not-recent' } }
    }
    expect((await createTauriApi().openVaultRecent('/elsewhere')).error).toBe(
      ko.vaultMain.notRecent
    )
  })

  it('저장 거절 코드는 Electron 판과 같은 문장으로, 원문은 칸막이 뒤에', async () => {
    const api = createTauriApi()
    const reject =
      (code: string, detail = ''): Reply =>
      () => {
        throw { code, detail }
      }
    const cases: [string, string, string][] = [
      ['file-changed', '', ko.wikiMain.fileChanged],
      ['md-only', '', ko.wikiMain.editMdOnly],
      ['bad-path', '', ko.mainErrors.badPath],
      ['edit-locked', 'note', ko.vaultMain.editNote],
      ['draft-pending', '', ko.mainErrors.draftPending(ko.mainErrors.thenSave)],
      ['conflict-pending', '', ko.syncMain.conflictPending(ko.mainErrors.thenSave)],
      ['git-missing', '', ko.mainErrors.appDamaged],
      ['save-failed', 'disk full', `${ko.mainErrors.saveFailed}${DETAIL_MARK}disk full`]
    ]
    for (const [code, detail, text] of cases) {
      replies['wiki_write_page'] = reject(code, detail)
      expect(await api.writeWikiPage('wiki/a.md', 'x', 'h')).toEqual({ error: text })
    }
    replies['wiki_write_page'] = (args) => {
      expect(args).toEqual({ rel: 'wiki/a.md', text: 'x', baseHash: 'h' })
      return { hash: 'new' }
    }
    expect(await api.writeWikiPage('wiki/a.md', 'x', 'h')).toEqual({ ok: true, hash: 'new' })
    replies['vault_list_tree'] = reject('no-vault')
    expect(await api.listVaultTree()).toEqual({ error: ko.common.noVault })
  })

  it('읽은 글은 공유 파서로 페이지가 된다', async () => {
    replies['wiki_read_page'] = () => ({
      text: '---\ntitle: 회의\n---\n[[다른 문서]]\n',
      hash: 'h1'
    })
    const read = await createTauriApi().readWikiPage('wiki/회의.md')
    if ('error' in read) throw new Error(read.error)
    expect(read.hash).toBe('h1')
    expect(read.page.rel).toBe('wiki/회의.md')
    expect(read.page.links.map((l) => l.target)).toEqual(['다른 문서'])
  })

  it('편집 잠금은 활동 이름을 문장으로, 없으면 null', async () => {
    replies['wiki_get_edit_lock'] = () => 'ingest'
    expect(await createTauriApi().getEditLock()).toBe(ko.vaultMain.editIngest)
    replies['wiki_get_edit_lock'] = () => null
    expect(await createTauriApi().getEditLock()).toBeNull()
  })

  it('보관함 파일 변경 알림을 받는다', async () => {
    const got: string[][] = []
    const off = createTauriApi().onWikiChanged((rels) => got.push(rels))
    await new Promise((r) => setTimeout(r, 0))
    await emit('wiki:changed', ['wiki/a.md'])
    off()
    await emit('wiki:changed', ['wiki/b.md'])
    expect(got).toEqual([['wiki/a.md']])
  })

  it('보관함 파일 주소는 Rust 가 심은 꼴을 따른다 — Windows 는 http://vault.localhost', () => {
    expect(vaultUrl('wiki/그림 #1.png')).toBe('vault://local/wiki/%EA%B7%B8%EB%A6%BC%20%231.png')
    window.__DOKI_BOOT__ = {
      theme: 'light',
      language: 'ko',
      vaultOrigin: 'http://vault.localhost',
      hasVault: true
    }
    const url = vaultUrl('wiki/a.png')
    expect(url).toBe('http://vault.localhost/wiki/a.png')
    expect(vaultUrlPath(url)).toBe('wiki/a.png')
    expect(vaultUrlPath('https://example.com/wiki/a.png')).toBeNull()
  })

  it('만들기·보관함으로 쓰기 — 실패 사유는 폴더를 붙인 사전 문장, 결과(adopted·starter)는 그대로', async () => {
    replies['vault_create'] = (args) => {
      expect(args).toEqual({ template: 'work' })
      return {
        ...status,
        error: { code: 'setup-failed', dir: '/d', reason: { kind: 'empty-only' } }
      }
    }
    expect((await createTauriApi().createVault('work')).error).toBe(
      `${ko.vaultMain.emptyOnly} (/d)`
    )
    replies['vault_create'] = (args) => {
      expect(args).toEqual({ template: null })
      return {
        ...status,
        error: {
          code: 'setup-failed',
          dir: '/d',
          reason: { kind: 'unknown-template', name: 'x' }
        }
      }
    }
    expect((await createTauriApi().createVault()).error).toBe(
      `${ko.vaultMain.unknownTemplate('x')} (/d)`
    )
    replies['vault_create_starter'] = (args) => {
      expect(args).toEqual({ pickParent: true, github: false })
      return { ...status, starter: { via: 'local' }, adopted: null }
    }
    const starter = await createTauriApi().createStarterVault({ github: false, pickParent: true })
    expect(starter.starter).toEqual({ via: 'local' })
    expect('adopted' in starter).toBe(false)
    // GitHub 길 — 템플릿으로 만든 내 저장소, 뼈대 길의 올리기 실패는 사전 문장으로
    replies['vault_create_starter'] = (args) => {
      expect(args).toEqual({ pickParent: false, github: true })
      return { ...status, starter: { via: 'template', repo: 'mina/doki' } }
    }
    expect((await createTauriApi().createStarterVault({ github: true })).starter).toEqual({
      via: 'template',
      repo: 'mina/doki'
    })
    replies['vault_create_starter'] = () => ({
      ...status,
      starter: {
        via: 'skeleton',
        publishError: {
          kind: 'repo',
          failure: { why: { kind: 'starter-taken', name: 'doki', tries: 10 } }
        }
      }
    })
    expect((await createTauriApi().createStarterVault({ github: true })).starter).toEqual({
      via: 'skeleton',
      publishError: ko.githubMain.starterTaken('doki', 10)
    })
    replies['vault_create_starter'] = () => ({
      ...status,
      starter: {
        via: 'skeleton',
        repo: 'mina/doki',
        publishError: { kind: 'push', reason: { kind: 'public-repo' } }
      }
    })
    expect((await createTauriApi().createStarterVault({ github: true })).starter).toEqual({
      via: 'skeleton',
      repo: 'mina/doki',
      publishError: ko.syncMain.publicRepo
    })
    // 로그인을 확인하지 못했거나 저장소를 만들지 못했으면 말없이 이 컴퓨터에만 만들지 않고 사유를 보인다
    replies['vault_create_starter'] = () => ({ ...status, error: { code: 'login-unchecked' } })
    expect((await createTauriApi().createStarterVault({ github: true })).error).toBe(
      ko.vaultMain.loginUnchecked
    )
    replies['vault_create_starter'] = () => ({
      ...status,
      error: { code: 'starter', failure: { why: { kind: 'starter-failed', status: 500 } } }
    })
    expect((await createTauriApi().createStarterVault({ github: true })).error).toBe(
      ko.githubMain.starterFailed(500)
    )
    replies['vault_create_starter'] = () => ({
      ...status,
      error: { code: 'clone', reason: { kind: 'empty' } }
    })
    expect((await createTauriApi().createStarterVault({ github: true })).error).toBe(
      ko.syncMain.cloneEmpty
    )
    replies['vault_adopt'] = () => ({ ...status, adopted: { queued: 3, kept: ['wiki/INDEX.md'] } })
    expect((await createTauriApi().adoptVault()).adopted).toEqual({
      queued: 3,
      kept: ['wiki/INDEX.md']
    })
    replies['vault_adopt'] = () => ({ ...status, error: { code: 'pick-adopt-first' } })
    expect((await createTauriApi().adoptVault()).error).toBe(ko.vaultMain.pickAdoptFirst)
    replies['vault_adopt_preview'] = () => null
    expect(await createTauriApi().adoptPreview()).toBeNull()
  })

  it('문서 기록 — 목록은 그대로, 없는 버전·실패는 사전 문장으로', async () => {
    const history = { versions: [], recorded: false, truncated: false, labelsPartial: false }
    replies['wiki_doc_history'] = (args) => {
      expect(args).toEqual({ rel: 'wiki/a.md' })
      return history
    }
    expect(await createTauriApi().docHistory('wiki/a.md')).toEqual(history)
    replies['wiki_doc_at'] = () => '처음\n'
    expect(await createTauriApi().docAt('wiki/a.md', 'a'.repeat(40))).toEqual({ text: '처음\n' })
    replies['wiki_doc_at'] = () => {
      throw { code: 'version-missing', detail: '' }
    }
    expect(await createTauriApi().docAt('wiki/a.md', 'b')).toEqual({
      error: ko.wikiMain.versionMissing
    })
    replies['wiki_doc_history'] = () => {
      throw { code: 'history-failed', detail: 'fatal: x' }
    }
    expect(await createTauriApi().docHistory('wiki/a.md')).toEqual({
      error: `${ko.wikiMain.historyFailed}${DETAIL_MARK}fatal: x`
    })
  })
})
