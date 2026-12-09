// @vitest-environment jsdom
// 사이드바 레일+패널 — 보관함 "바꾸기" 는 설정의 보관함 묶음으로 가고, 위치는 단추 설명으로 들리고,
// 레일 칸은 글자가 보이며 파일 칸이 문서 자리로 데려온다.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { SetupContext } from '../../hooks/use-setup'
import type { SetupState } from '../../hooks/use-setup-state'
import { useWorkbench } from '../../store/workbench'
import { VAULT_SECTION } from '../../lib/reveal-settings'
import type { PanelWidth } from './use-panel-width'

vi.mock('./sidebar-panes', () => ({ SidebarPanes: () => <div data-testid="panes" /> }))
vi.mock('./sync-line', () => ({ SyncLine: () => null }))
vi.mock('./share-line', () => ({ ShareLine: () => null }))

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
    onWikiChanged: () => () => undefined,
    // 레일 로고 메뉴가 업데이트 상태를 읽는다
    getUpdateState: async () => ({ kind: 'off' }),
    onUpdateChanged: () => () => undefined
  }
  host = document.body.appendChild(document.createElement('div'))
  root = createRoot(host)
  useWorkbench.setState({ view: 'doc', vaultDir: VAULT })
})

afterEach(() => {
  act(() => root.unmount())
  document.body.innerHTML = ''
  delete (window as unknown as { api?: unknown }).api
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
    // 설정은 대화상자다 — 중앙 화면은 그대로이고 보관함 묶음을 넘겨 연다
    expect(useWorkbench.getState()).toMatchObject({
      view: 'doc',
      settingsOpen: true,
      settingsSection: VAULT_SECTION
    })
  })

  it('레일 설정 칸은 대화상자를 연다 — 중앙 화면은 그대로, 열려 있는 동안 현재 표시', async () => {
    await mount()
    act(() => byTestId('nav-settings')!.click())
    expect(useWorkbench.getState()).toMatchObject({ view: 'doc', settingsOpen: true })
    expect(byTestId('nav-settings')!.getAttribute('aria-current')).toBe('page')
  })

  it('보관함 위치는 마우스 없이도 단추 설명으로 들린다', async () => {
    await mount()
    const button = byTestId('sidebar-brand')!.querySelector('button')!
    const described = document.getElementById(button.getAttribute('aria-describedby')!)
    expect(described?.textContent).toBe(`보관함 위치: ${VAULT}`)
  })

  // 옛 "문서로 돌아가기" 단추 자리 — 레일 파일 칸이 문서 자리로 데려온다(DESIGN.md § 셸)
  it('지식 관리에서 레일 파일 칸을 누르면 문서 자리와 파일 트리로 돌아온다', async () => {
    useWorkbench.setState({ view: 'knowledge', sidebarPane: 'tags' })
    await mount()
    const files = byTestId('nav-files')!
    expect(files.getAttribute('aria-current')).toBeNull()
    act(() => files.click())
    expect(useWorkbench.getState().view).toBe('doc')
    expect(useWorkbench.getState().sidebarPane).toBe('files')
    expect(files.getAttribute('aria-current')).toBe('page')
  })

  it('레일 칸마다 글자가 보이고 레일은 패널 왼쪽에 선다', async () => {
    await mount()
    const rail = byTestId('sidebar-rail')!
    for (const id of ['files', 'tags', 'knowledge', 'guide', 'settings']) {
      expect(rail.querySelector(`[data-testid="nav-${id}"]`)?.textContent?.trim()).not.toBe('')
    }
    expect(
      rail.compareDocumentPosition(byTestId('panes')!) & Node.DOCUMENT_POSITION_FOLLOWING
    ).not.toBe(0)
  })

  // 접어도 언마운트하지 않는다 — 편 폴더·스크롤·센 수가 다시 시작되면 안 된다
  it('접은 사이드바도 패널 몸통이 마운트된 채다', async () => {
    await act(async () =>
      root.render(
        <SetupContext.Provider value={setup}>
          <Sidebar panel={{ width: 240 } as PanelWidth} shown={false} />
        </SetupContext.Provider>
      )
    )
    expect(byTestId('panes')).not.toBeNull()
    expect(byTestId('sidebar-panel')!.className).toContain('hidden')
    // 패널을 접어도 레일은 남는다 — 좁은 창에서 설정·지식 관리 입구가 사라지지 않게
    expect(byTestId('sidebar')!.className).not.toContain('hidden')
    expect(byTestId('nav-settings')).not.toBeNull()
  })

  it('레일 맨 위는 로고 메뉴 단추, 맨 아래는 설정 칸 다음 도움말 칸이다', async () => {
    await mount()
    const rail = byTestId('sidebar-rail')!
    expect(rail.firstElementChild?.querySelector('[data-testid="logo-menu"]')).not.toBeNull()
    expect(rail.lastElementChild).toBe(byTestId('help-menu'))
    expect(byTestId('help-menu')!.previousElementSibling).toBe(byTestId('nav-settings'))
    // 패널에는 예전 다시 시작 줄이 없다 — 업데이트는 로고 메뉴가 맡는다
    expect(byTestId('sidebar-update-restart')).toBeNull()
  })

  it('보관함 안을 오가는 칸(파일·태그·지식 관리)이 위, 사용 안내는 따로 칸이 없다', async () => {
    await mount()
    const ids = [...byTestId('sidebar-rail')!.querySelectorAll('[data-testid^="nav-"]')]
      .map((el) => el.getAttribute('data-testid'))
      .filter((id) => !id!.startsWith('nav-badge') && !id!.startsWith('nav-detail'))
    expect(ids).toEqual(['nav-files', 'nav-tags', 'nav-knowledge', 'nav-settings'])
    expect(byTestId('nav-guide')).toBeNull()
  })
})
