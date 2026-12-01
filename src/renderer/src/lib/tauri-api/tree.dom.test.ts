// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { DETAIL_MARK } from '../../../../shared/engine-failure'
import { messages } from '../../../../shared/i18n'
import { createTauriApi } from './index'

const ko = messages('ko')
type Reply = (args: Record<string, unknown>) => unknown

describe('Tauri 파일 트리 편집 어댑터', () => {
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

  it('만들기 — 기본 이름은 사전 값을 실어 보내고 { rel } 로 돌려준다', async () => {
    replies['vault_create_note'] = (args) => {
      expect(args).toEqual({ folder: 'p', name: null, untitled: ko.vaultMain.untitled })
      return 'p/제목 없음.md'
    }
    replies['vault_create_folder'] = (args) => {
      expect(args).toEqual({ parent: '', name: '기획', newFolder: ko.vaultMain.newFolder })
      return '기획'
    }
    const api = createTauriApi()
    expect(await api.createVaultNote('p')).toEqual({ rel: 'p/제목 없음.md' })
    expect(await api.createVaultFolder('', '기획')).toEqual({ rel: '기획' })
  })

  it('이름 바꾸기·옮기기·휴지통 — 옛 반환 모양 그대로', async () => {
    replies['vault_rename_entry'] = (args) => {
      expect(args).toEqual({ rel: 'a.md', name: 'b', nameHasExt: false })
      return 'b.md'
    }
    replies['vault_move_entry'] = (args) => {
      expect(args).toEqual({ rel: 'a.md', toFolder: 'x' })
      return 'x/a.md'
    }
    replies['vault_trash_entry'] = (args) => {
      expect(args).toEqual({ rel: 'a.md' })
      return null
    }
    const api = createTauriApi()
    expect(await api.renameVaultEntry('a.md', 'b')).toEqual({ rel: 'b.md' })
    expect(await api.moveVaultEntry('a.md', 'x')).toEqual({ rel: 'x/a.md' })
    expect(await api.trashVaultEntry('a.md')).toEqual({ ok: true })
  })

  it('거절 종류를 사전 문장으로 — 겹침·보호 자리·바쁨·보관함 없음', async () => {
    const api = createTauriApi()
    replies['vault_create_note'] = fail({
      kind: 'refused',
      why: { kind: 'name-taken', name: '회의록.md' }
    })
    expect(await api.createVaultNote('', '회의록')).toEqual({
      error: ko.vaultMain.nameTaken('회의록.md')
    })
    replies['vault_trash_entry'] = fail({ kind: 'refused', why: { kind: 'raw-locked' } })
    expect(await api.trashVaultEntry('raw/x.md')).toEqual({ error: ko.vaultMain.rawLocked })
    replies['vault_rename_entry'] = fail({ kind: 'ai-writing' })
    expect(await api.renameVaultEntry('a.md', 'b')).toEqual({ error: ko.mainErrors.aiWriting })
    replies['vault_move_entry'] = fail({ kind: 'ingest-writing' })
    expect(await api.moveVaultEntry('a.md', 'x')).toEqual({ error: ko.mainErrors.ingestWriting })
    replies['vault_create_folder'] = fail({ kind: 'no-vault' })
    expect(await api.createVaultFolder('')).toEqual({ error: ko.common.noVault })
  })

  it('파일 시스템·휴지통 실패는 작업별 앞말 뒤에 원문을 접는다', async () => {
    const api = createTauriApi()
    replies['vault_create_note'] = fail({ kind: 'failed', detail: 'EACCES' })
    expect(await api.createVaultNote('')).toEqual({
      error: `${ko.wikiMain.createFailed}${DETAIL_MARK}EACCES`
    })
    replies['vault_rename_entry'] = fail({ kind: 'failed', detail: 'busy' })
    expect(await api.renameVaultEntry('a.md', 'b')).toEqual({
      error: `${ko.wikiMain.renameFailed}${DETAIL_MARK}busy`
    })
    replies['vault_trash_entry'] = fail({ kind: 'failed', detail: 'no trash' })
    expect(await api.trashVaultEntry('a.md')).toEqual({
      error: `${ko.wikiMain.trashFailed}${DETAIL_MARK}no trash`
    })
  })
})
