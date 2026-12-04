// @vitest-environment jsdom
// 좁아서 저절로 접힌 채팅 칸만 넓어질 때 다시 열린다 — 사람이 열고 닫은 칸은 그대로 둔다.
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { useWorkbench } from '../../store/workbench'
import { useChatNarrowInit } from './use-chat-narrow-init'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const Shell = ({ floating }: { floating: boolean }): null => {
  useChatNarrowInit(floating)
  return null
}

let root: Root
beforeEach(() => {
  root = createRoot(document.createElement('div'))
  useWorkbench.setState({ chatOpen: true })
})
afterEach(() => {
  act(() => root.unmount())
  useWorkbench.setState(useWorkbench.getInitialState())
})

const width = (floating: boolean): void => act(() => root.render(<Shell floating={floating} />))
const user = (chatOpen: boolean): void => act(() => useWorkbench.setState({ chatOpen }))
const open = (): boolean => useWorkbench.getState().chatOpen

describe('useChatNarrowInit', () => {
  it('좁아지면 접고, 넓어지면 저절로 접은 칸을 다시 연다', () => {
    width(false)
    expect(open()).toBe(true)
    width(true)
    expect(open()).toBe(false)
    width(false)
    expect(open()).toBe(true)
  })

  it('사람이 접어 둔 칸은 좁아졌다 넓어져도 접힌 채다', () => {
    width(false)
    user(false)
    width(true)
    width(false)
    expect(open()).toBe(false)
  })

  it('좁은 채로 사람이 열었다 닫으면 넓어져도 열지 않는다', () => {
    width(true)
    expect(open()).toBe(false)
    user(true)
    user(false)
    width(false)
    expect(open()).toBe(false)
  })
})
