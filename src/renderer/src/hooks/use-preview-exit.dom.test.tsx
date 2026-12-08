// @vitest-environment jsdom
// 문서만 보기(미리보기)를 끝내는 길 — 문서 화면을 벗어나거나 채팅 칸이 열리면, Esc 를 누르면, 이 전환이 사라지면 끝난다.
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { useWorkbench } from '../store/workbench'
import { usePreviewExit } from './use-preview-exit'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const Probe = (): null => {
  usePreviewExit()
  return null
}

const roots: Root[] = []
const widths: number[] = []

const mount = async (): Promise<Root> => {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  await act(async () => root.render(<Probe />))
  return root
}

const state = (): ReturnType<typeof useWorkbench.getState> => useWorkbench.getState()

const enter = async (chatOpen: boolean): Promise<void> => {
  useWorkbench.setState({ view: 'doc', chatOpen, preview: null, paletteOpen: false })
  await act(async () => state().enterPreview())
}

const esc = async (target: EventTarget, prevent = false): Promise<void> => {
  const e = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })
  if (prevent) e.preventDefault()
  await act(async () => void target.dispatchEvent(e))
}

const setWidth = (width: number): void => {
  widths.push(window.innerWidth)
  Object.defineProperty(window, 'innerWidth', { value: width, configurable: true })
}

beforeEach(() => useWorkbench.setState({ view: 'doc', chatOpen: true, preview: null }))

afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
  const was = widths.pop()
  if (was !== undefined)
    Object.defineProperty(window, 'innerWidth', { value: was, configurable: true })
  useWorkbench.setState({ preview: null, chatOpen: true, paletteOpen: false })
})

describe('usePreviewExit — 끝나는 길', () => {
  it('들어간 직후에는 그대로 둔다 — 채팅 칸을 닫은 것이 끝내는 신호로 읽히지 않는다', async () => {
    await mount()
    await enter(true)
    expect(state().preview).toEqual({ chat: true })
    expect(state().chatOpen).toBe(false)
  })

  it('홈·다른 화면으로 가면 끝내고 채팅 칸을 들어가기 전 값으로 돌린다', async () => {
    for (const chat of [true, false]) {
      await mount()
      await enter(chat)
      await act(async () => useWorkbench.setState({ view: 'home' }))
      expect(state().preview).toBeNull()
      expect(state().chatOpen).toBe(chat)
      for (const root of roots.splice(0)) act(() => root.unmount())
    }
  })

  it('미리보기 중에 채팅 칸이 열리면(토글·⌘J 어느 길이든) 끝내고 열린 채로 둔다', async () => {
    await mount()
    await enter(false)
    await act(async () => state().toggleChat())
    expect(state().preview).toBeNull()
    expect(state().chatOpen).toBe(true)

    await enter(true)
    await act(async () => state().askChat())
    expect(state().preview).toBeNull()
    expect(state().chatOpen).toBe(true)
  })

  it('채팅 칸이 문서 위에 뜨는 좁은 창이면 접힌 채로 나온다', async () => {
    setWidth(700)
    await mount()
    await enter(true)
    await act(async () => useWorkbench.setState({ view: 'home' }))
    expect(state().preview).toBeNull()
    expect(state().chatOpen).toBe(false)
  })

  it('이 전환이 사라지면(SetupGate 가 안내로 바꿈) 나가는 길이 없는 채 갇히지 않게 끝낸다', async () => {
    const root = await mount()
    await enter(true)
    await act(async () => root.unmount())
    roots.splice(roots.indexOf(root), 1)
    expect(state()).toMatchObject({ preview: null, chatOpen: true })
  })
})

describe('usePreviewExit — Esc', () => {
  it('초점이 문서 밖 아무 데나 있을 때 나오고 채팅 칸은 들어가기 전 값이다', async () => {
    await mount()
    await enter(true)
    await esc(document.body)
    expect(state()).toMatchObject({ preview: null, chatOpen: true })
  })

  it('입력칸·편집기·대화상자·메뉴 안의 Esc 는 가로채지 않는다', async () => {
    await mount()
    for (const make of [
      () => document.createElement('input'),
      () => {
        const d = document.createElement('div')
        d.className = 'cm-editor'
        d.setAttribute('contenteditable', 'true')
        return d
      },
      () => {
        const d = document.createElement('div')
        d.setAttribute('role', 'dialog')
        return d
      },
      () => {
        const d = document.createElement('div')
        d.setAttribute('role', 'alertdialog')
        return d
      },
      () => {
        const d = document.createElement('div')
        d.setAttribute('role', 'menu')
        return d
      }
    ]) {
      await enter(true)
      const host = make()
      const inner = document.createElement('button')
      host.appendChild(inner)
      document.body.appendChild(host)
      await esc(inner)
      expect(state().preview).not.toBeNull()
      host.remove()
      await act(async () => state().leavePreview())
    }
  })

  it('이미 처리된 Esc 와 팔레트가 떠 있을 때는 그대로 둔다', async () => {
    await mount()
    await enter(true)
    await esc(document.body, true)
    expect(state().preview).not.toBeNull()
    useWorkbench.setState({ paletteOpen: true })
    await esc(document.body)
    expect(state().preview).not.toBeNull()
  })
})
