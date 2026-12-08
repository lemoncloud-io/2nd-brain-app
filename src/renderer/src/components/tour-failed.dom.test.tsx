// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, expect, it, vi } from 'vitest'
import { useWorkbench } from '../store/workbench'
import { lazyPart } from './lazy-part'
import { TourFailed } from './tour-failed'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

afterEach(() => {
  document.body.innerHTML = ''
  useWorkbench.setState({ tourOpen: false })
  vi.restoreAllMocks()
})

// 업데이트 직후 조각 파일이 바뀌어 못 받으면 tourOpen 이 true 로 남아 알약을 다시 눌러도 아무 일이 없었다(2026-12-08 리뷰)
it('투어 조각을 못 받으면 열림 표시를 내려 다음 누름이 다시 받게 한다', async () => {
  vi.spyOn(console, 'error').mockImplementation(() => {})
  const Broken = lazyPart(
    () => Promise.reject(new Error('chunk gone')),
    () => null,
    TourFailed
  )
  useWorkbench.setState({ tourOpen: true })
  const root = createRoot(document.body.appendChild(document.createElement('div')))
  await act(async () => root.render(<Broken />))
  await act(async () => {})
  expect(useWorkbench.getState().tourOpen).toBe(false)
  act(() => root.unmount())
})
