// @vitest-environment jsdom
// 쓸 때 받는 조각을 못 받으면 그 조각의 열림 표시를 내려 둔다 — 다음 누름이 다시 받는다(소개 투어·설정 대화상자·소리 대화상자가 같이 쓴다).
import { afterEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { useWorkbench } from '../store/workbench'
import { lazyPart } from './lazy-part'
import { ResetOnFail } from './reset-on-fail'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let root: Root

afterEach(() => {
  act(() => root.unmount())
  document.body.innerHTML = ''
  useWorkbench.setState({ tourOpen: false })
  delete (window as unknown as { api?: unknown }).api
  vi.restoreAllMocks()
})

const mount = async (ui: React.JSX.Element): Promise<void> => {
  root = createRoot(document.body.appendChild(document.createElement('div')))
  await act(async () => root.render(ui))
  await act(async () => void (await new Promise((r) => setTimeout(r, 0))))
}

describe('ResetOnFail', () => {
  it('그리는 것은 없고 마운트되면 reset 을 한 번 부른다', async () => {
    const reset = vi.fn()
    await mount(<ResetOnFail reset={reset} />)
    expect(document.body.textContent).toBe('')
    expect(reset).toHaveBeenCalledTimes(1)
  })

  // 업데이트 직후 조각 파일이 바뀌어 못 받으면 tourOpen 이 true 로 남아 알약을 다시 눌러도 아무 일이 없었다(2026-12-08 리뷰)
  it('조각을 못 받으면 열림 표시를 내려 다음 누름이 다시 받게 한다', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => undefined)
    ;(window as unknown as { api: unknown }).api = { reportRenderError: () => Promise.resolve() }
    const close = (): void => useWorkbench.getState().setTourOpen(false)
    const Broken = lazyPart(
      () => Promise.reject(new Error('chunk gone')),
      () => null,
      () => <ResetOnFail reset={close} />
    )
    useWorkbench.setState({ tourOpen: true })
    await mount(<Broken />)
    expect(useWorkbench.getState().tourOpen).toBe(false)
  })
})
