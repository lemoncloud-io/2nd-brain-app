// @vitest-environment jsdom
// 계정 메뉴 — 로그인이면 이름·설정·도움말·로그아웃, 아니면 GitHub 로그인. 로그아웃은 확인을 거친다(바로 끊지 않는다).
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { SetupContext } from '../../hooks/use-setup'
import type { SetupState } from '../../hooks/use-setup-state'
import { useWorkbench } from '../../store/workbench'
import { FakeResizeObserver } from '../../views/chat/fake-resize-observer'
import { AccountMenu } from './account-menu'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
;(globalThis as { ResizeObserver?: unknown }).ResizeObserver = FakeResizeObserver

const roots: Root[] = []
const githubSignOut = vi.fn<() => Promise<void>>()
const refreshGithub = vi.fn()

const tick = (): Promise<void> => act(async () => void (await new Promise((r) => setTimeout(r, 0))))

const mount = async (github: SetupState['github']): Promise<void> => {
  // 몸통 묶음을 먼저 받아 둔다 — 첫 시험이 받는 중에 눌리지 않게
  await import('./account-menu-body')
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  await act(async () =>
    root.render(
      <SetupContext.Provider value={{ github, refreshGithub } as unknown as SetupState}>
        <AccountMenu />
      </SetupContext.Provider>
    )
  )
  await tick()
  await tick()
}

const byId = (id: string): HTMLElement | null =>
  document.querySelector<HTMLElement>(`[data-testid="${id}"]`)

const open = async (): Promise<void> => {
  await act(async () => {
    const trigger = byId('account-menu')!
    trigger.focus()
    trigger.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))
  })
}

const choose = async (id: string): Promise<void> => {
  await act(async () => byId(id)?.click())
  await tick()
}

beforeEach(() => {
  githubSignOut.mockReset().mockResolvedValue(undefined)
  refreshGithub.mockReset()
  ;(window as unknown as { api: unknown }).api = { githubSignOut }
  useWorkbench.setState({ view: 'home', settingsOpen: false, settingsSection: null })
})

afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
  delete (window as unknown as { api?: unknown }).api
})

describe('계정 메뉴 — 로그인한 사람', () => {
  it('이름과 설정·도움말·로그아웃이 선다', async () => {
    await mount({ loggedIn: true, login: 'me' })
    expect(byId('account-menu')?.textContent).toContain('me')
    await open()
    expect(byId('account-menu-name')?.textContent).toBe('me')
    for (const id of ['settings', 'help', 'signout']) {
      expect(byId('account-menu-' + id), id).not.toBeNull()
    }
    expect(byId('account-menu-login')).toBeNull()
  })

  it('설정은 설정 대화상자를, 도움말은 사용 안내를 연다', async () => {
    await mount({ loggedIn: true, login: 'me' })
    await open()
    await choose('account-menu-settings')
    expect(useWorkbench.getState().settingsOpen).toBe(true)
    await open()
    await choose('account-menu-help')
    expect(useWorkbench.getState().view).toBe('guide')
  })

  it('로그아웃은 확인을 거친다 — 확인 전에는 끊지 않고, 취소하면 끊지 않는다', async () => {
    await mount({ loggedIn: true, login: 'me' })
    await open()
    await choose('account-menu-signout')
    expect(byId('account-signout-confirm')).not.toBeNull()
    expect(githubSignOut).not.toHaveBeenCalled()
    await act(async () => byId('account-signout-cancel')?.click())
    await tick()
    expect(githubSignOut).not.toHaveBeenCalled()
    expect(byId('account-signout-confirm')).toBeNull()
  })

  it('확인하면 로그아웃하고 로그인 상태를 다시 읽는다', async () => {
    await mount({ loggedIn: true, login: 'me' })
    await open()
    await choose('account-menu-signout')
    await act(async () => byId('account-signout-confirm-action')?.click())
    await tick()
    expect(githubSignOut).toHaveBeenCalledTimes(1)
    expect(refreshGithub).toHaveBeenCalled()
    expect(byId('account-signout-confirm')).toBeNull()
  })

  it('다시 열면 지난번 실패 문장이 남지 않는다', async () => {
    githubSignOut.mockRejectedValue(new Error('network'))
    vi.spyOn(console, 'error').mockImplementation(() => undefined)
    await mount({ loggedIn: true, login: 'me' })
    await open()
    await choose('account-menu-signout')
    await act(async () => byId('account-signout-confirm-action')?.click())
    await tick()
    expect(byId('account-signout-failed')).not.toBeNull()
    await act(async () => byId('account-signout-cancel')?.click())
    await tick()
    await open()
    await choose('account-menu-signout')
    expect(byId('account-signout-failed')).toBeNull()
  })

  it('로그아웃이 실패하면 확인창을 열어 둔 채 사유를 보인다', async () => {
    githubSignOut.mockRejectedValue(new Error('network'))
    vi.spyOn(console, 'error').mockImplementation(() => undefined)
    await mount({ loggedIn: true, login: 'me' })
    await open()
    await choose('account-menu-signout')
    await act(async () => byId('account-signout-confirm-action')?.click())
    await tick()
    expect(byId('account-signout-failed')).not.toBeNull()
    expect(byId('account-signout-confirm')).not.toBeNull()
    expect(refreshGithub).not.toHaveBeenCalled()
  })
})

describe('계정 메뉴 — 로그인 전', () => {
  it('GitHub 로그인이 서고 로그아웃·이름은 없다 — 누르면 설정의 GitHub 묶음으로 간다', async () => {
    await mount({ loggedIn: false })
    expect(byId('account-menu')?.textContent).toContain('GitHub 로그인')
    await open()
    expect(byId('account-menu-signout')).toBeNull()
    expect(byId('account-menu-name')).toBeNull()
    await choose('account-menu-login')
    expect(useWorkbench.getState()).toMatchObject({
      settingsOpen: true,
      settingsSection: 'settings-github'
    })
  })

  it('아직 로그인 상태를 모르면 로그아웃도 로그인도 내지 않는다', async () => {
    await mount(null)
    await open()
    expect(byId('account-menu-signout')).toBeNull()
    expect(byId('account-menu-login')).toBeNull()
  })
})
