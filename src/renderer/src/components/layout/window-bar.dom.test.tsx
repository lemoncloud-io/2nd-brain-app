// @vitest-environment jsdom
// 창 맨 위 줄 — 빈 곳만 창 끌기 영역이고, 신호등 자리는 macOS Tauri 창에만 비운다.
import { afterEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { WindowBar } from './window-bar'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const roots: Root[] = []
afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
  delete (window as { __DOKI_BOOT__?: unknown }).__DOKI_BOOT__
  delete (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__
  vi.restoreAllMocks()
})

const draw = (): HTMLElement => {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  act(() =>
    root.render(
      <WindowBar
        leading={<button type="button">left</button>}
        trailing={<button type="button">right</button>}
      >
        <div role="tablist" aria-label="tabs" />
      </WindowBar>
    )
  )
  return container.querySelector<HTMLElement>('[data-testid="window-bar"]')!
}

describe('창 머리줄', () => {
  // 끌기는 빈 곳에서만 — 단추·탭 위에서 끌리면 누를 수 없다
  it('줄과 빈 칸만 창 끌기 영역이다', () => {
    const bar = draw()
    expect(bar.hasAttribute('data-tauri-drag-region')).toBe(true)
    const drag = bar.querySelector('[data-testid="window-bar-drag"]')!
    expect(drag.hasAttribute('data-tauri-drag-region')).toBe(true)
    for (const button of bar.querySelectorAll('button')) {
      expect(button.hasAttribute('data-tauri-drag-region')).toBe(false)
    }
    expect(bar.querySelector('[role="tablist"]')!.hasAttribute('data-tauri-drag-region')).toBe(
      false
    )
  })

  // 신호등 자리는 macOS Tauri 창에만 — Windows·웹 e2e 에서 비면 줄 왼쪽이 빈다
  // 웹 e2e 는 mockIPC 가 __TAURI_INTERNALS__ 를 깔아도 부팅 값이 없다
  it('Tauri 밖에서는 신호등 자리를 비우지 않는다', () => {
    ;(window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = {}
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(
      'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)'
    )
    expect(draw().dataset.trafficLights).toBeUndefined()
  })

  it('macOS Tauri 창에서는 신호등 자리를 비운다', () => {
    ;(window as { __DOKI_BOOT__?: unknown }).__DOKI_BOOT__ = {}
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(
      'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)'
    )
    expect(draw().dataset.trafficLights).toBe('')
  })

  // Windows 창은 부팅 값이 있어도 기본 제목 줄이다 — 신호등 자리를 비우면 제목 줄 아래 왼쪽이 78px 빈다
  it('Windows Tauri 창에서는 신호등 자리를 비우지 않는다', () => {
    ;(window as { __DOKI_BOOT__?: unknown }).__DOKI_BOOT__ = {}
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(
      'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Edg/131.0.0.0'
    )
    expect(draw().dataset.trafficLights).toBeUndefined()
  })
})
