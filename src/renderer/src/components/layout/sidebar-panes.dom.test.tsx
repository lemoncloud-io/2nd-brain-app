// @vitest-environment jsdom
// 사이드바 칸 — 파일·태그 보기 전환.
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { useWorkbench } from '../../store/workbench'
import { SidebarPanes } from './sidebar-panes'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const roots: Root[] = []
afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
})

beforeEach(() => {
  ;(window as unknown as { api: unknown }).api = {
    listTags: () => Promise.resolve([]),
    onWikiChanged: () => () => {}
  }
  useWorkbench.setState({ sidebarPane: 'files', tree: [] })
})

const mount = (): HTMLElement => {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  act(() => root.render(<SidebarPanes />))
  return container
}

describe('보기 전환', () => {
  const tab = (c: HTMLElement, id: string): HTMLElement | null =>
    c.querySelector(`[data-testid="sidebar-pane-${id}"]`)

  const click = (el: HTMLElement): void => {
    act(() => {
      el.dispatchEvent(new MouseEvent('click', { bubbles: true }))
    })
  }

  it('파일·태그가 글자로 보인다', () => {
    const container = mount()
    expect(tab(container, 'files')?.textContent).toContain('파일')
    expect(tab(container, 'tags')?.textContent).toContain('태그')
  })

  it('태그 칸에 친 거르개는 보기를 오가도 남는다', async () => {
    window.api = {
      listTags: () => Promise.resolve([{ tag: '회의', count: 2 }]),
      onWikiChanged: () => () => {}
    } as unknown as typeof window.api
    useWorkbench.setState({ sidebarPane: 'tags' })
    const container = mount()
    const filter = container.querySelector<HTMLInputElement>('[data-testid="tag-filter"]')!
    // React 제어 입력 — 네이티브 setter 로 값을 넣어야 onChange 가 돈다
    const nativeSetter = Object.getOwnPropertyDescriptor(
      window.HTMLInputElement.prototype,
      'value'
    )?.set
    act(() => {
      nativeSetter?.call(filter, '회의')
      filter.dispatchEvent(new Event('input', { bubbles: true }))
    })
    click(tab(container, 'files')!)
    click(tab(container, 'tags')!)
    await act(async () => {
      await Promise.resolve()
    })
    expect(container.querySelector<HTMLInputElement>('[data-testid="tag-filter"]')?.value).toBe(
      '회의'
    )
  })
})
