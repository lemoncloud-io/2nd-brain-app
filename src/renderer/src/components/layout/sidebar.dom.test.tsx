// @vitest-environment jsdom
// 사이드바 머리와 아래 묶음 — 보관함 "바꾸기" 는 설정의 보관함 묶음으로 가고, 위치는 단추 설명으로 들리고,
// "문서로 돌아가기" 는 트리를 밀지 않는 자리에 뜬다.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { SetupContext } from '../../hooks/use-setup'
import type { SetupState } from '../../hooks/use-setup-state'
import { useWorkbench } from '../../store/workbench'
import { VAULT_SECTION } from '../../lib/reveal-settings'
import type { PanelWidth } from './use-panel-width'

const reveal = vi.hoisted(() => vi.fn())
vi.mock('../../lib/reveal-settings', async (original) => ({
  ...(await original<typeof import('../../lib/reveal-settings')>()),
  revealSettingsSection: reveal
}))
vi.mock('./sidebar-panes', () => ({ SidebarPanes: () => <div data-testid="panes" /> }))
vi.mock('./sync-line', () => ({ SyncLine: () => null }))
vi.mock('./share-line', () => ({ ShareLine: () => null }))
vi.mock('./update-restart', () => ({ UpdateRestart: () => null }))

const { Sidebar } = await import('./sidebar')

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const VAULT = '/Users/me/Documents/Doki'
let root: Root
let host: HTMLDivElement

beforeEach(() => {
  ;(window as unknown as { api: unknown }).api = {
    getAppInfo: async () => ({ version: '0.0.0' }),
    getEngineStatus: async () => ({ engine: 'claude', cli: {}, auth: { loggedIn: true } }),
    getVaultStatus: async () => ({ vaultDir: VAULT, valid: true, missing: [], recentVaults: [] }),
    listReview: async () => ({ error: '', idle: true }),
    listReviewItems: async () => [],
    onWikiChanged: () => () => undefined
  }
  host = document.body.appendChild(document.createElement('div'))
  root = createRoot(host)
  useWorkbench.setState({ view: 'doc', vaultDir: VAULT })
})

afterEach(() => {
  act(() => root.unmount())
  document.body.innerHTML = ''
  delete (window as unknown as { api?: unknown }).api
  reveal.mockReset()
  useWorkbench.setState(useWorkbench.getInitialState())
})

const setup = {
  vault: 'ok',
  engine: 'ok',
  journey: { clippings: 0, ingested: true, merged: true },
  sync: null,
  remote: null
} as unknown as SetupState

const mount = async (): Promise<void> => {
  await act(async () =>
    root.render(
      <SetupContext.Provider value={setup}>
        <Sidebar panel={{ width: 240 } as PanelWidth} shown />
      </SetupContext.Provider>
    )
  )
}

const byTestId = (id: string): HTMLElement | null => host.querySelector(`[data-testid="${id}"]`)

describe('Sidebar', () => {
  it('보관함 바꾸기는 설정 맨 위가 아니라 보관함 묶음으로 데려간다', async () => {
    await mount()
    act(() => byTestId('sidebar-brand')!.querySelector('button')!.click())
    expect(useWorkbench.getState().view).toBe('settings')
    expect(reveal).toHaveBeenCalledWith(VAULT_SECTION)
  })

  it('보관함 위치는 마우스 없이도 단추 설명으로 들린다', async () => {
    await mount()
    const button = byTestId('sidebar-brand')!.querySelector('button')!
    const described = document.getElementById(button.getAttribute('aria-describedby')!)
    expect(described?.textContent).toBe(`보관함 위치: ${VAULT}`)
  })

  it('문서로 돌아가기는 파일 트리 아래에 떠서 트리를 밀지 않는다', async () => {
    await mount()
    expect(byTestId('nav-back-doc')).toBeNull()
    await act(async () => useWorkbench.setState({ view: 'knowledge' }))
    const back = byTestId('nav-back-doc')!
    expect(
      byTestId('panes')!.compareDocumentPosition(back) & Node.DOCUMENT_POSITION_FOLLOWING
    ).not.toBe(0)
  })

  it('사용 안내는 설정 바로 위에 있고 누르면 사용 안내를 연다', async () => {
    await mount()
    const guide = byTestId('nav-guide')!
    expect(guide.nextElementSibling).toBe(byTestId('nav-settings'))
    act(() => guide.click())
    expect(useWorkbench.getState().view).toBe('guide')
    expect(guide.getAttribute('aria-current')).toBe('page')
  })
})
