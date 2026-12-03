// @vitest-environment jsdom
// 저장 안 한 편집이 있으면 main 이 창 닫기·종료를 막는다 — 편집 표시를 밀어 주고, 막혔다는 푸시에 확인을 세운다.
import { afterEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { useWorkbench } from '../store/workbench'
import { useCloseGuard } from './use-close-guard'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const roots: Root[] = []
let blocked: ((action: 'close' | 'quit') => void) | null = null
const setEditorDirty = vi.fn(() => Promise.resolve())
const closeWindow = vi.fn(() => Promise.resolve())

const Host = (): null => {
  useCloseGuard()
  return null
}

const mount = (): void => {
  blocked = null
  setEditorDirty.mockClear()
  closeWindow.mockClear()
  window.api = {
    setEditorDirty,
    closeWindow,
    onCloseBlocked: vi.fn((listener: (action: 'close' | 'quit') => void) => {
      blocked = listener
      return () => undefined
    })
  } as unknown as typeof window.api
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  act(() => root.render(<Host />))
}

describe('useCloseGuard', () => {
  it('편집 표시가 바뀔 때마다 main 에 밀어 준다(처음 값 포함)', () => {
    act(() => useWorkbench.setState({ editorDirty: false }))
    mount()
    expect(setEditorDirty).toHaveBeenLastCalledWith(false)
    act(() => useWorkbench.setState({ editorDirty: true }))
    expect(setEditorDirty).toHaveBeenLastCalledWith(true)
  })

  it('닫기가 막히면 확인을 세우고, 버리기를 고르면 closeWindow 를 한 번 부른다', () => {
    act(() => useWorkbench.setState({ editorDirty: true, pendingNavigation: null }))
    mount()
    act(() => blocked?.('close'))
    expect(useWorkbench.getState().pendingNavigation).not.toBeNull()
    expect(closeWindow).not.toHaveBeenCalled()
    act(() => useWorkbench.getState().confirmNavigation())
    expect(closeWindow).toHaveBeenCalledTimes(1)
    expect(useWorkbench.getState().editorDirty).toBe(false)
  })

  it('계속 편집을 고르면 닫지 않는다', () => {
    act(() => useWorkbench.setState({ editorDirty: true, pendingNavigation: null }))
    mount()
    act(() => blocked?.('quit'))
    act(() => useWorkbench.getState().cancelNavigation())
    expect(closeWindow).not.toHaveBeenCalled()
  })
})

afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
  useWorkbench.setState({ editorDirty: false, pendingNavigation: null })
})
