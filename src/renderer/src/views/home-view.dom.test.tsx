// @vitest-environment jsdom
// 홈 — 최근 보관함 카드(지금 열린 것은 "열려 있음", 다른 것을 누르면 보관함 바꾸기와 같은 길), 새 보관함, 설정, 보관함으로 돌아가기.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import type { VaultStatus } from '../../../shared/ipc-contract'
import { SetupContext } from '../hooks/use-setup'
import type { SetupState } from '../hooks/use-setup-state'
import { useWorkbench } from '../store/workbench'
import { FakeResizeObserver } from './chat/fake-resize-observer'
import { HomeView } from './home-view'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
;(globalThis as { ResizeObserver?: unknown }).ResizeObserver = FakeResizeObserver

const CURRENT = '/Users/me/Documents/Doki'
const OTHER = '/Users/me/Documents/Team'

const roots: Root[] = []
const getVaultStatus = vi.fn<() => Promise<VaultStatus>>()
const openVaultRecent = vi.fn<(dir: string) => Promise<VaultStatus>>()
const createVault = vi.fn<() => Promise<VaultStatus>>()

const status = (over: Partial<VaultStatus> = {}): VaultStatus => ({
  vaultDir: CURRENT,
  valid: true,
  missing: [],
  recentVaults: [CURRENT, OTHER],
  ...over
})

const tick = (): Promise<void> => act(async () => void (await new Promise((r) => setTimeout(r, 0))))

const mount = async (setup: Partial<SetupState> = {}): Promise<void> => {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  const value = {
    remote: null,
    remoteKnown: true,
    github: { loggedIn: true, login: 'me' },
    refreshGithub: vi.fn(),
    ...setup
  } as unknown as SetupState
  await act(async () =>
    root.render(
      <SetupContext.Provider value={value}>
        <HomeView />
      </SetupContext.Provider>
    )
  )
  await tick()
}

const byId = (id: string): HTMLElement | null =>
  document.querySelector<HTMLElement>(`[data-testid="${id}"]`)
const cards = (): HTMLElement[] => [
  ...document.querySelectorAll<HTMLElement>('[data-testid="home-vault-card"]')
]

beforeEach(() => {
  getVaultStatus.mockReset().mockResolvedValue(status())
  openVaultRecent.mockReset().mockImplementation(async (dir) => status({ vaultDir: dir }))
  createVault.mockReset().mockResolvedValue(status())
  ;(window as unknown as { api: unknown }).api = {
    getVaultStatus,
    openVaultRecent,
    createVault,
    getAppInfo: async () => ({ version: '1.2.3' })
  }
  useWorkbench.setState({ view: 'home', editorDirty: false, pendingNavigation: null })
})

afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
  delete (window as unknown as { api?: unknown }).api
  useWorkbench.setState({ settingsOpen: false, settingsSection: null })
})

describe('홈 — 최근 보관함 카드', () => {
  it('최근 보관함마다 카드가 서고 지금 열린 것은 "열려 있음"과 상태를 보인다', async () => {
    await mount()
    expect(cards()).toHaveLength(2)
    const current = cards().find((c) => c.dataset.current !== undefined)!
    expect(current.textContent).toContain('Doki')
    expect(current.querySelector('[data-testid="home-vault-open-badge"]')?.textContent).toBe(
      '열려 있음'
    )
    expect(current.textContent).toContain('내 PC 에만')
    // 다른 보관함은 위치를 보인다
    expect(cards().find((c) => c !== current)?.textContent).toContain(OTHER)
    // 그림이 없으면 이름 머리글자 면
    expect(current.textContent?.startsWith('D')).toBe(true)
  })

  it('팀 저장소가 연결돼 있으면 팀과 함께라고 말한다', async () => {
    await mount({ remote: { url: 'https://github.com/o/r', webUrl: 'https://github.com/o/r' } })
    expect(byId('home-vault-card')?.textContent).toContain('팀과 함께')
  })

  it('다른 보관함 카드를 누르면 보관함 바꾸기(openVaultRecent)를 부른다', async () => {
    await mount()
    const other = cards().find((c) => c.dataset.current === undefined)!
    await act(async () => other.click())
    expect(openVaultRecent).toHaveBeenCalledWith(OTHER)
    // 바꾼 뒤에는 홈에 머물지 않고 그 보관함의 문서 자리로 간다
    await tick()
    expect(useWorkbench.getState().view).not.toBe('home')
  })

  it('저장 안 한 글이 있으면 확인 전에는 바꾸지 않는다', async () => {
    useWorkbench.setState({ editorDirty: true })
    await mount()
    await act(async () =>
      cards()
        .find((c) => c.dataset.current === undefined)!
        .click()
    )
    expect(openVaultRecent).not.toHaveBeenCalled()
    expect(useWorkbench.getState().pendingNavigation).not.toBeNull()
  })

  it('바꾸기가 실패하면 사유를 보인다', async () => {
    openVaultRecent.mockResolvedValue(status({ error: '그 폴더를 열 수 없어요' }))
    await mount()
    await act(async () =>
      cards()
        .find((c) => c.dataset.current === undefined)!
        .click()
    )
    await tick()
    expect(byId('home-error')?.textContent).toContain('그 폴더를 열 수 없어요')
    // 실패하면 홈에 남는다
    expect(useWorkbench.getState().view).toBe('home')
  })

  it('지금 열린 카드를 누르면 보관함(문서 탭)으로 돌아간다', async () => {
    useWorkbench.getState().openHome()
    expect(useWorkbench.getState().view).toBe('home')
    await mount()
    await act(async () =>
      cards()
        .find((c) => c.dataset.current !== undefined)!
        .click()
    )
    expect(useWorkbench.getState().view).not.toBe('home')
  })

  it('최근 보관함이 없으면 그렇다고 말한다', async () => {
    getVaultStatus.mockResolvedValue(status({ vaultDir: null, recentVaults: [] }))
    await mount()
    expect(cards()).toHaveLength(0)
    expect(byId('home-empty')?.textContent).toContain('아직 연 보관함이 없어요')
  })
})

describe('홈 — 왼쪽 목록', () => {
  it('새 보관함은 보관함 만들기(createVault)를 부른다', async () => {
    await mount()
    await act(async () => byId('home-new-vault')?.click())
    expect(createVault).toHaveBeenCalledTimes(1)
  })

  it('설정은 설정 대화상자를 열고, 앱 버전이 보인다', async () => {
    await mount()
    expect(byId('home-version')?.textContent).toContain('1.2.3')
    await act(async () => byId('home-settings')?.click())
    expect(useWorkbench.getState().settingsOpen).toBe(true)
  })

  it('아래에 계정 행이 있고, 목록에는 이름이 붙는다', async () => {
    await mount()
    expect(byId('account-menu')?.textContent).toContain('me')
    expect(document.querySelector('aside')?.getAttribute('aria-label')).toBe('홈')
  })

  it('로그인 상태를 읽는 동안 계정 행은 자리 글이고 로그인 전이라고 말하지 않는다', async () => {
    await mount({ github: null })
    expect(byId('account-menu')?.textContent).not.toContain('GitHub 로그인')
    expect(byId('account-menu')?.textContent).toContain('…')
  })
})
