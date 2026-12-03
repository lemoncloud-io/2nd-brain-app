// @vitest-environment jsdom
// 빈 탭은 설명이 아니라 할 일을 보인다 — 몇 가지가 서고, 누르면 그 일이 일어난다.
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { useWorkbench } from '../store/workbench'
import { emptyTab } from '../store/tabs'
import { SetupContext } from '../hooks/use-setup'
import type { SetupState } from '../hooks/use-setup-state'
import type { Journey } from '../../../shared/ipc-contract'
import { BlankTab } from './blank-tab'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const roots: Root[] = []
afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
})

beforeEach(() => {
  useWorkbench.setState({
    view: 'doc',
    tabs: [emptyTab()],
    tabAt: 0,
    selectedPage: null,
    selectedSource: null,
    docMode: 'page',
    paletteOpen: false,
    editing: null,
    editorDirty: false,
    pendingNavigation: null,
    tree: []
  })
})

const FIRST_STEPS_LEFT: Journey = { clippings: 0, ingested: false, merged: false }

const mount = (journey: Journey | null = FIRST_STEPS_LEFT): HTMLElement => {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  act(() =>
    root.render(
      <SetupContext.Provider value={{ journey } as unknown as SetupState}>
        <BlankTab />
      </SetupContext.Provider>
    )
  )
  return container
}

const press = (container: HTMLElement, testId: string): void => {
  act(() => container.querySelector<HTMLButtonElement>(`[data-testid="${testId}"]`)!.click())
}

const ids = (container: HTMLElement): (string | null)[] =>
  [...container.querySelectorAll('button')].map((b) => b.getAttribute('data-testid'))

describe('빈 탭', () => {
  it('첫걸음이 남았으면 시작하기는 같은 크기의 줄로 맨 아래에 선다', () => {
    const container = mount()
    expect(ids(container)).toEqual([
      'blank-open',
      'blank-new-note',
      'blank-web',
      'blank-close',
      'blank-start'
    ])
    expect(container.querySelector('[data-testid="blank-start"]')?.className).toBe(
      container.querySelector('[data-testid="blank-open"]')?.className
    )
  })

  it('첫걸음을 다 끝냈거나 아직 모르면 시작하기 줄이 없다', () => {
    const expected = ['blank-open', 'blank-new-note', 'blank-web', 'blank-close']
    expect(ids(mount({ clippings: 0, ingested: true, merged: true }))).toEqual(expected)
    for (const root of roots.splice(0)) act(() => root.unmount())
    document.body.innerHTML = ''
    expect(ids(mount(null))).toEqual(expected)
  })

  it('시작하기 줄을 누르면 시작하기로 간다', () => {
    press(mount(), 'blank-start')
    expect(useWorkbench.getState().view).toBe('start')
  })

  it('문서 찾아 열기는 ⌘K 와 같은 자리를 연다', () => {
    press(mount(), 'blank-open')
    expect(useWorkbench.getState().paletteOpen).toBe(true)
  })

  it('이 탭 닫기는 마지막 한 장이면 비운다', () => {
    useWorkbench.getState().newTab()
    expect(useWorkbench.getState().tabs).toHaveLength(2)
    press(mount(), 'blank-close')
    expect(useWorkbench.getState().tabs).toHaveLength(1)
  })

  it('단축키 표시는 지금 표와 같다 — 닫기는 ⌘W, 새 노트 만들기는 단축키 없음', () => {
    const container = mount()
    const isMac = navigator.userAgent.includes('Mac')
    const keyOf = (testId: string): string | undefined => {
      const button = container.querySelector(`[data-testid="${testId}"]`)!
      return button.querySelector('kbd')?.textContent ?? undefined
    }
    expect(keyOf('blank-new-note')).toBeUndefined()
    expect(keyOf('blank-close')).toBe(isMac ? '⌘W' : 'Ctrl+W')
  })

  it('단축키 표시는 잘리지 않고 전문이 title에 있다', () => {
    const container = mount()
    const kbds = [...container.querySelectorAll('kbd')]
    expect(kbds.length).toBeGreaterThan(0)
    for (const kbd of kbds) {
      expect(kbd.getAttribute('title')).toBe(kbd.textContent)
      expect(kbd.className).toContain('truncate')
    }
  })
})
