// @vitest-environment jsdom
// 쓸 때 받는 조각(맨 아래 단추·"+" 메뉴·소리 대화상자)을 못 받으면 말없이 사라지지 않는다 —
// 단추 자리에 "다시 불러오기", 소리 대화상자는 열림 표시를 내린다.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { ChatBottomLine } from './chat-bottom-line'
import { ChatAttachMenu } from './chat-composer'
import { ChatPaneHeader } from './chat-pane-header'
import type { ChatSession } from './use-chat-session'

// 받는 길이 깨진 상태 — 업데이트로 파일이 바뀐 직후·디스크 오류와 같다
vi.mock('./chat-bottom-menus', () => {
  throw new Error('chunk gone')
})
vi.mock('./chat-attach-menu', () => {
  throw new Error('chunk gone')
})
vi.mock('../../components/agent-sound', () => {
  throw new Error('chunk gone')
})

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const roots: Root[] = []
const mount = async (node: React.ReactNode): Promise<void> => {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  await act(async () => root.render(node))
  // 받기가 실패해 경계가 잡을 때까지
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 20))
  })
}

const byId = (testId: string): HTMLElement | null =>
  document.querySelector<HTMLElement>(`[data-testid="${testId}"]`)

beforeEach(() => {
  // 못 받은 일은 앱 기록으로 간다 — 시험에서는 받아 둘 곳만
  window.api = { reportError: vi.fn(async () => undefined) } as unknown as typeof window.api
  vi.spyOn(console, 'error').mockImplementation(() => undefined)
})

afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
  vi.restoreAllMocks()
})

describe('못 받은 조각', () => {
  it('맨 아래 단추를 못 받으면 다시 불러오기 단추가 서고, AI 연결 줄은 그대로 있다', async () => {
    await mount(<ChatBottomLine chat={{} as ChatSession} onCompactAsk={() => undefined} />)
    const retry = byId('part-retry')
    expect(retry).not.toBeNull()
    expect(retry?.getAttribute('aria-label')).toBe('다시 불러오기')
    expect(byId('chat-engine-line')).not.toBeNull()
    // 누르면 새로 받아 본다 — 그래도 못 받으면 단추가 다시 선다(사라지지 않는다)
    await act(async () => retry?.click())
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 20))
    })
    expect(byId('part-retry')).not.toBeNull()
  })

  it('"+" 메뉴를 못 받으면 그 자리에 다시 불러오기 단추가 선다', async () => {
    await mount(
      <ChatAttachMenu
        onPickFiles={() => undefined}
        onPickImages={() => undefined}
        onQuickCommand={() => undefined}
      />
    )
    expect(byId('part-retry')).not.toBeNull()
    expect(byId('chat-attach')).toBeNull()
  })

  it('소리 대화상자를 못 받으면 열림 표시를 내린다 — 종을 다시 눌러 다시 받을 수 있다', async () => {
    await mount(<ChatPaneHeader floating={false} ingestRunning={false} />)
    const bell = byId('chat-bell')!
    await act(async () => bell.click())
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 20))
    })
    expect(document.querySelector('[role="dialog"]')).toBeNull()
    // 열림 표시가 내려가 있다 — 다시 누르면 다시 받으려 든다(눌러도 아무 일이 없는 상태가 아니다)
    const report = window.api.reportError as ReturnType<typeof vi.fn>
    const before = report.mock.calls.length
    await act(async () => bell.click())
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 20))
    })
    expect(report.mock.calls.length).toBeGreaterThan(before)
  })
})
