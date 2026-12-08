// @vitest-environment jsdom
// 문서 머리 "…" 메뉴 — 여섯 항목이 순서대로 서고, 각 항목이 지금 있는 동작(트리 요청·옆에 열기·기록·Finder)을 그대로 부른다.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { useWorkbench } from '../store/workbench'
import { FakeResizeObserver } from '../views/chat/fake-resize-observer'
import { DocMenu } from './doc-menu'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
// Radix 메뉴는 크기 관찰자를 쓴다 — jsdom 에는 없다
;(globalThis as { ResizeObserver?: unknown }).ResizeObserver = FakeResizeObserver

const roots: Root[] = []
const revealInFinder = vi.fn<(rel: string) => Promise<void>>()

const tick = (): Promise<void> => act(async () => void (await new Promise((r) => setTimeout(r, 0))))

const mount = async (): Promise<void> => {
  // 몸통 묶음을 먼저 받아 둔다 — 시험이 받는 중에 단추를 누르지 않게
  await import('./doc-menu-body')
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  await act(async () => root.render(<DocMenu rel="wiki/people/kim.md" />))
  await tick()
  await tick()
}

const byId = (testId: string): HTMLElement | null =>
  document.querySelector<HTMLElement>(`[data-testid="${testId}"]`)

const open = async (): Promise<void> => {
  await act(async () => {
    const trigger = byId('doc-menu')!
    trigger.focus()
    trigger.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))
  })
}

const choose = async (testId: string): Promise<void> => {
  await act(async () => byId(testId)?.click())
  await tick()
}

beforeEach(() => {
  revealInFinder.mockReset().mockResolvedValue(undefined)
  ;(window as unknown as { api: unknown }).api = {
    revealInFinder,
    getAppInfo: () => Promise.resolve({ platform: 'darwin' })
  }
  useWorkbench.setState({
    view: 'doc',
    split: null,
    chatOpen: true,
    chatTab: 'chat',
    historyFrom: null,
    treeRequest: null,
    preview: null,
    sidebarPane: 'tags'
  })
})

afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
  delete (window as unknown as { api?: unknown }).api
})

describe('문서 머리 메뉴', () => {
  it('여섯 항목이 정해진 순서로 서고 중복이 없다', async () => {
    await mount()
    await open()
    const ids = [...document.querySelectorAll<HTMLElement>('[role="menu"] [data-testid]')].map(
      (el) => el.dataset.testid
    )
    expect(ids).toEqual([
      'doc-menu-rename',
      'doc-menu-split',
      'doc-menu-new-note',
      'doc-menu-history',
      'doc-menu-reveal',
      'doc-menu-trash'
    ])
    expect(document.querySelector('[role="menu"] [role="separator"]')).not.toBeNull()
    expect(byId('doc-menu')?.getAttribute('aria-label')).toBe('더 보기')
  })

  it('이름 바꾸기·새 노트·휴지통은 트리에 일을 시킨다', async () => {
    await mount()
    await open()
    await choose('doc-menu-rename')
    expect(useWorkbench.getState().treeRequest).toEqual({
      kind: 'rename',
      rel: 'wiki/people/kim.md'
    })
    expect(useWorkbench.getState().sidebarPane).toBe('files')
    await open()
    await choose('doc-menu-new-note')
    expect(useWorkbench.getState().treeRequest).toEqual({
      kind: 'newNote',
      rel: 'wiki/people/kim.md'
    })
    await open()
    await choose('doc-menu-trash')
    expect(useWorkbench.getState().treeRequest).toEqual({
      kind: 'trash',
      rel: 'wiki/people/kim.md'
    })
  })

  it('오른쪽에 열기는 분할로 열고, Finder 는 그 문서를 보여 준다', async () => {
    await mount()
    await open()
    await choose('doc-menu-split')
    expect(useWorkbench.getState().split).toBe('wiki/people/kim.md')
    await open()
    await choose('doc-menu-reveal')
    expect(revealInFinder).toHaveBeenCalledWith('wiki/people/kim.md')
  })

  it('기록은 옆 칸 기록 탭을 켜고 다시 누르면 끈다', async () => {
    await mount()
    await open()
    await choose('doc-menu-history')
    expect(useWorkbench.getState()).toMatchObject({ chatOpen: true, chatTab: 'history' })
    await open()
    expect(byId('doc-menu-history')?.getAttribute('aria-checked')).toBe('true')
    await choose('doc-menu-history')
    expect(useWorkbench.getState().chatTab).toBe('chat')
  })
})

describe('좁은 창', () => {
  const setWidth = (width: number): number => {
    const was = window.innerWidth
    Object.defineProperty(window, 'innerWidth', { value: width, configurable: true })
    return was
  }

  it('채팅 칸을 접어도 사이드바가 못 들어가는 창이면 이름 바꾸기·새 노트를 막는다', async () => {
    const was = setWidth(640)
    try {
      await mount()
      await open()
      for (const id of ['doc-menu-rename', 'doc-menu-new-note']) {
        expect(byId(id)?.getAttribute('aria-disabled'), id).toBe('true')
      }
      // 휴지통은 확인 창이 따로 떠서 사이드바가 필요 없다
      expect(byId('doc-menu-trash')?.getAttribute('aria-disabled')).toBeNull()
      await choose('doc-menu-rename')
      expect(useWorkbench.getState().treeRequest).toBeNull()
    } finally {
      setWidth(was)
    }
  })

  it('들어가는 창이면 막지 않는다', async () => {
    await mount()
    await open()
    expect(byId('doc-menu-rename')?.getAttribute('aria-disabled')).toBeNull()
  })
})
