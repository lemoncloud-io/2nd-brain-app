// @vitest-environment jsdom
// 메뉴 몸통을 못 받아도 로고·도움말·문서 머리 단추가 말없이 죽지 않는다 — 다시 불러오기 단추가 그 자리에 선다.
import { afterEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { DocMenu } from '../doc-menu'
import { AccountMenu } from './account-menu'
import { HelpMenu } from './help-menu'
import { LogoMenu } from './logo-menu'
import { SetupContext } from '../../hooks/use-setup'
import type { SetupState } from '../../hooks/use-setup-state'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

// 몸통 묶음을 못 받는 사정 — 둘 다 import 가 거절된다
vi.mock('./help-menu-body', () => {
  throw new Error('chunk gone')
})
vi.mock('./account-menu-body', () => {
  throw new Error('chunk gone')
})
vi.mock('./logo-menu-body', () => {
  throw new Error('chunk gone')
})
vi.mock('../doc-menu-body', () => {
  throw new Error('chunk gone')
})

const roots: Root[] = []

afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
  delete (window as unknown as { api?: unknown }).api
  vi.restoreAllMocks()
})

const mount = async (ui: React.JSX.Element): Promise<void> => {
  vi.spyOn(console, 'error').mockImplementation(() => undefined)
  ;(window as unknown as { api: unknown }).api = {
    getUpdateState: () => Promise.resolve({ kind: 'idle' }),
    onUpdateChanged: () => () => undefined,
    reportRenderError: () => Promise.resolve()
  }
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  await act(async () => root.render(ui))
  await act(async () => void (await new Promise((r) => setTimeout(r, 0))))
}

describe('메뉴 몸통을 못 받았을 때', () => {
  it('도움말 단추 자리에 다시 불러오기가 선다', async () => {
    await mount(<HelpMenu />)
    expect(document.querySelector('[data-testid="part-retry"]')).not.toBeNull()
  })

  it('로고 단추 자리에 다시 불러오기가 선다', async () => {
    await mount(<LogoMenu />)
    expect(document.querySelector('[data-testid="part-retry"]')).not.toBeNull()
  })

  it('문서 머리 "…" 자리에 다시 불러오기가 선다', async () => {
    await mount(<DocMenu rel="wiki/a.md" />)
    expect(document.querySelector('[data-testid="part-retry"]')).not.toBeNull()
  })

  it('계정 행 자리에 다시 불러오기가 선다', async () => {
    await mount(
      <SetupContext.Provider value={{ github: null } as unknown as SetupState}>
        <AccountMenu />
      </SetupContext.Provider>
    )
    expect(document.querySelector('[data-testid="part-retry"]')).not.toBeNull()
  })
})
