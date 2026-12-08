// @vitest-environment jsdom
// 설정 대화상자 조각을 못 받으면 열림 표시를 내려 둔다 — 다음 누름이 다시 받는다(소개 투어와 같은 길).
import { afterEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { lazyPart } from './lazy-part'
import { SettingsFailed } from './settings-failed'
import { useWorkbench } from '../store/workbench'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let root: Root

afterEach(() => {
  act(() => root.unmount())
  document.body.innerHTML = ''
  useWorkbench.setState({ settingsOpen: false, settingsSection: null })
  delete (window as unknown as { api?: unknown }).api
  vi.restoreAllMocks()
})

describe('SettingsFailed', () => {
  it('못 받으면 settingsOpen 이 내려가고 호스트를 걷는다', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => undefined)
    ;(window as unknown as { api: unknown }).api = { reportRenderError: () => Promise.resolve() }
    useWorkbench.setState({ settingsOpen: true, settingsSection: 'ai-settings' })
    const Dialog = lazyPart<{ onFailed: () => void }>(
      () => Promise.reject(new Error('chunk gone')),
      () => null,
      SettingsFailed
    )
    const onFailed = vi.fn()
    root = createRoot(document.body.appendChild(document.createElement('div')))
    await act(async () => root.render(<Dialog onFailed={onFailed} />))
    await act(async () => void (await new Promise((r) => setTimeout(r, 0))))
    expect(useWorkbench.getState()).toMatchObject({ settingsOpen: false, settingsSection: null })
    // 호스트를 걷어야 다음 누름이 실패한 조각 대신 새로 받는다
    expect(onFailed).toHaveBeenCalled()
  })
})
