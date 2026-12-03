// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { DETAIL_MARK } from '../../../../shared/engine-failure'
import { messages } from '../../../../shared/i18n'
import { createTauriApi } from './index'

const ko = messages('ko')
type Reply = (args: Record<string, unknown>) => unknown

describe('Tauri 보관함 곁일 어댑터', () => {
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

  it('체크리스트·배지는 Rust 값을 그대로 돌려준다', async () => {
    replies['vault_get_journey'] = () => ({ clippings: 2, ingested: true, merged: false })
    replies['vault_get_changes'] = () => ({ 'a.md': 'new', 'b.md': 'changed' })
    const api = createTauriApi()
    expect(await api.getJourney()).toEqual({ clippings: 2, ingested: true, merged: false })
    expect(await api.getVaultChanges()).toEqual({ 'a.md': 'new', 'b.md': 'changed' })
    replies['vault_get_journey'] = () => null
    expect(await api.getJourney()).toBeNull()
  })

  it('되돌리기 — 확인 여부를 보내고 미리보기·완료는 그대로 돌려준다', async () => {
    const seen: unknown[] = []
    replies['vault_restore'] = (args) => {
      seen.push(args)
      return args.confirmed
        ? { status: 'done', carried: ['a.md'], awaiting: [] }
        : { status: 'confirm', carried: ['a.md'], awaiting: ['b.md'] }
    }
    const api = createTauriApi()
    expect(await api.restoreVault(false)).toEqual({
      status: 'confirm',
      carried: ['a.md'],
      awaiting: ['b.md']
    })
    expect(await api.restoreVault(true)).toEqual({
      status: 'done',
      carried: ['a.md'],
      awaiting: []
    })
    expect(seen).toEqual([{ confirmed: false }, { confirmed: true }])
  })

  it('되돌리기 거절 — 종류마다 옛 판과 같은 사전 문장', async () => {
    const refuse = (reason: Record<string, unknown>): void => {
      replies['vault_restore'] = () => ({ status: 'refused', reason })
    }
    const api = createTauriApi()
    const reasonOf = async (): Promise<string> => {
      const result = await api.restoreVault(true)
      if (result.status !== 'refused') throw new Error('refused 여야 한다')
      return result.reason
    }
    refuse({ kind: 'no-vault' })
    expect(await reasonOf()).toBe(ko.vaultMain.noOpenVault)
    refuse({ kind: 'read-only-folder' })
    expect(await reasonOf()).toBe(ko.vaultMain.readOnlyFolder)
    refuse({ kind: 'draft' })
    expect(await reasonOf()).toBe(ko.syncMain.restoreDraft)
    refuse({ kind: 'pick' })
    expect(await reasonOf()).toBe(ko.syncMain.restorePick)
    refuse({ kind: 'foreign' })
    expect(await reasonOf()).toBe(ko.syncMain.restoreForeign)
    refuse({ kind: 'busy' })
    expect(await reasonOf()).toBe(ko.syncMain.restoreBusy)
    refuse({ kind: 'local', files: ['wiki/a.md', 'wiki/b.md'] })
    expect(await reasonOf()).toBe(ko.syncMain.restoreLocal('wiki/a.md, wiki/b.md'))
    refuse({ kind: 'switch' })
    expect(await reasonOf()).toBe(ko.syncMain.restoreSwitch)
    refuse({ kind: 'carry' })
    expect(await reasonOf()).toBe(ko.syncMain.restoreCarry)
    refuse({ kind: 'no-default-branch' })
    expect(await reasonOf()).toBe(ko.mainErrors.noDefaultBranch)
    refuse({ kind: 'git-missing' })
    expect(await reasonOf()).toBe(ko.mainErrors.appDamaged)
    refuse({ kind: 'failed', detail: 'boom' })
    expect(await reasonOf()).toBe(`${ko.vaultSettings.restoreFailed}${DETAIL_MARK}boom`)
  })

  it('새 창 열기 — 취소·성공·비보관함·실행 실패를 옛 반환 모양으로', async () => {
    const api = createTauriApi()
    replies['vault_open_in_new_window'] = () => ({ status: 'cancelled' })
    expect(await api.openVaultInNewWindow()).toEqual({ opened: false })
    replies['vault_open_in_new_window'] = () => ({ status: 'opened' })
    expect(await api.openVaultInNewWindow()).toEqual({ opened: true })
    replies['vault_open_in_new_window'] = () => ({
      status: 'not-vault',
      dir: '/x/y',
      missing: ['wiki', 'raw']
    })
    expect(await api.openVaultInNewWindow()).toEqual({
      opened: false,
      error: ko.vaultMain.notVault('wiki·raw', '/x/y')
    })
    replies['vault_open_in_new_window'] = () => ({ status: 'spawn-failed', detail: 'no exe' })
    expect(await api.openVaultInNewWindow()).toEqual({
      opened: false,
      error: ko.vaultMain.newWindowFailed
    })
  })
})
