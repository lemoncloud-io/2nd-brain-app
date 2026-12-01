// @vitest-environment jsdom
// 웹 탭 담기 — 담기가 거절되면 실패 문장이 한 번만 붙는다.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import type { AddResult } from '../../../shared/ipc-contract'
import { useWorkbench } from '../store/workbench'
import { WebView } from './web-view'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const api = {
  webClip: vi.fn<(tabId: string) => Promise<AddResult>>(),
  webSetBounds: vi.fn<() => Promise<void>>().mockResolvedValue(undefined),
  webCapture: vi.fn<() => Promise<string | null>>().mockResolvedValue(null),
  webNavigate: vi.fn<() => Promise<void>>().mockResolvedValue(undefined),
  webEnsure: vi.fn<() => Promise<void>>().mockResolvedValue(undefined)
}
;(window as unknown as { api: typeof api }).api = api
;(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class {
  observe = vi.fn()
  disconnect = vi.fn()
}

let root: Root
let host: HTMLDivElement

beforeEach(() => {
  api.webClip.mockReset()
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  const { tabs, tabAt } = useWorkbench.getState()
  useWorkbench.setState({
    view: 'web',
    web: { url: 'https://example.com/a', title: 'A' },
    webStates: { [tabs[tabAt].id]: { loading: false, error: null } } as never
  })
})

afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

describe('WebView 담기', () => {
  it('담기가 거절되면 실패 문장이 한 번만 붙는다', async () => {
    api.webClip.mockRejectedValue({ code: 'web', detail: 'page went away' })
    await act(async () => root.render(<WebView />))
    await act(async () => host.querySelector<HTMLElement>('[data-testid="web-clip"]')?.click())
    const note = host.querySelector('[data-testid="web-clip-error"]')?.textContent ?? ''
    expect(note.split('이 페이지를 담지 못했어요').length - 1).toBe(1)
  })
})
