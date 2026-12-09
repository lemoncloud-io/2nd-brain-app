// @vitest-environment jsdom
// 읽기 / 미리보기 전환 — 미리보기 중에도 남아 나가는 길이 된다. 문서 화면에서만 보이는 것은 문서 화면(doc-view) 안에 있어서고 e2e 가 본다.
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { useWorkbench } from '../store/workbench'
import { DocModeToggle } from './doc-mode-toggle'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const roots: Root[] = []

const mount = async (): Promise<void> => {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  await act(async () => root.render(<DocModeToggle />))
}

const byId = (id: string): HTMLElement | null =>
  document.querySelector<HTMLElement>(`[data-testid="${id}"]`)

beforeEach(() => useWorkbench.setState({ view: 'doc', chatOpen: true, preview: null }))

afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
})

describe('DocModeToggle', () => {
  it('눌림 표시가 지금 모드를 따른다 — 미리보기를 누르면 들어가고 읽기를 누르면 나온다', async () => {
    await mount()
    expect(byId('doc-mode-read')?.getAttribute('aria-pressed')).toBe('true')
    expect(byId('doc-mode-preview')?.getAttribute('aria-pressed')).toBe('false')

    await act(async () => byId('doc-mode-preview')?.click())
    expect(useWorkbench.getState().preview).toEqual({ chat: true })
    expect(useWorkbench.getState().chatOpen).toBe(false)
    // 미리보기 중에도 전환은 남아 있다 — 나가는 길이다
    expect(byId('doc-mode-read')?.getAttribute('aria-pressed')).toBe('false')
    expect(byId('doc-mode-preview')?.getAttribute('aria-pressed')).toBe('true')

    await act(async () => byId('doc-mode-read')?.click())
    expect(useWorkbench.getState().preview).toBeNull()
    expect(useWorkbench.getState().chatOpen).toBe(true)
  })

  it('접혀 있던 채팅 칸은 읽기로 돌아와도 접힌 채다', async () => {
    useWorkbench.setState({ chatOpen: false })
    await mount()
    await act(async () => byId('doc-mode-preview')?.click())
    await act(async () => byId('doc-mode-read')?.click())
    expect(useWorkbench.getState().chatOpen).toBe(false)
  })
})
