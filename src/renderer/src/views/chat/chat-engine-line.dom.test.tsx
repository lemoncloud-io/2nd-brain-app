// @vitest-environment jsdom
// 입력칸 아래 AI 연결 줄과, 채팅 칸을 접었을 때 연결 끊김을 알리는 토글 점(2026-12-08 엔진 줄 이동).
import { afterEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { SetupContext } from '../../hooks/use-setup'
import type { SetupState } from '../../hooks/use-setup-state'
import { messages } from '../../../../shared/i18n'
import { ChatEngineLine } from './chat-engine-line'
import { ChatToggle } from '../../components/layout/chat-toggle'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const ko = messages('ko')
const roots: Root[] = []

const connected = {
  engine: 'claude',
  cli: { path: '/usr/local/bin/claude', version: '2.0.0' },
  auth: { loggedIn: true, email: 'me@example.com' }
} as unknown as SetupState['engineStatus']
const loggedOut = {
  engine: 'claude',
  cli: { path: '/usr/local/bin/claude', version: '2.0.0' },
  auth: { loggedIn: false }
} as unknown as SetupState['engineStatus']
const missing = {
  engine: 'codex',
  cli: { missing: true },
  auth: { loggedIn: false }
} as unknown as SetupState['engineStatus']

const render = async (
  node: React.ReactNode,
  engineStatus: SetupState['engineStatus']
): Promise<HTMLElement> => {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  await act(async () => {
    root.render(
      <SetupContext.Provider value={{ engineStatus, refresh: vi.fn() } as unknown as SetupState}>
        {node}
      </SetupContext.Provider>
    )
  })
  return container
}

afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
  delete (window as unknown as { api?: unknown }).api
})

const byTestId = (container: HTMLElement, id: string): HTMLElement | null =>
  container.querySelector(`[data-testid="${id}"]`)

describe('ChatEngineLine — 입력칸 아래 AI 연결 줄', () => {
  // N#3(2026-12-07): 시작하기가 확인한 준비 상태를 그대로 읽는다 — 따로 읽은 낡은 값이 아니라
  it('준비 상태의 연결을 말한다', async () => {
    // 따로 읽으면 나오는 낡은 값 — 시작하기가 연결하기 전 것이라 "설치 안 됨" 이다
    ;(window as unknown as { api: unknown }).api = { getEngineStatus: async () => missing }
    const line = byTestId(await render(<ChatEngineLine />, connected), 'chat-engine-line')!
    expect(line.textContent).toContain('Claude')
    expect(line.textContent).toContain(ko.shell.engineConnected('me@example.com'))
    expect(line.textContent).not.toContain(ko.shell.engineMissing)
    expect(line.dataset.tone).toBe('ok')
  })

  it('설치 안 됨·로그인 안 됨은 경고 점으로 선다', async () => {
    const out = byTestId(await render(<ChatEngineLine />, loggedOut), 'chat-engine-line')!
    expect(out.textContent).toContain(ko.shell.engineLoggedOut)
    expect(out.dataset.tone).toBe('warn')
    const gone = byTestId(await render(<ChatEngineLine />, missing), 'chat-engine-line')!
    expect(gone.textContent).toContain('Codex')
    expect(gone.textContent).toContain(ko.shell.engineMissing)
    expect(gone.dataset.tone).toBe('warn')
  })

  it('확인 전에는 확인 중이라고 말한다', async () => {
    const line = byTestId(await render(<ChatEngineLine />, null), 'chat-engine-line')!
    expect(line.textContent).toContain(ko.shell.checking)
    expect(line.dataset.tone).toBe('idle')
  })
})

describe('ChatToggle — 접힌 채팅 칸의 연결 끊김 표시', () => {
  const toggle = (open: boolean): React.ReactNode => <ChatToggle open={open} onToggle={vi.fn()} />

  it('채팅 칸을 접었을 때 연결이 끊겼으면 점을 찍고 단추 설명으로 풀이를 읽힌다', async () => {
    const c = await render(toggle(false), loggedOut)
    const button = byTestId(c, 'toggle-chat')!
    const described = button.getAttribute('aria-describedby')
    expect(byTestId(c, 'toggle-chat-alert')).not.toBeNull()
    expect(described).not.toBeNull()
    expect(c.querySelector('#' + described)?.textContent).toContain(ko.shell.engineLoggedOut)
  })

  it('연결됐거나 채팅 칸이 열려 있으면(입력 아래 줄이 보인다) 점도 설명도 없다', async () => {
    for (const [open, status] of [
      [false, connected],
      [true, loggedOut],
      [false, null]
    ] as const) {
      const c = await render(toggle(open), status)
      expect(byTestId(c, 'toggle-chat-alert')).toBeNull()
      expect(byTestId(c, 'toggle-chat')!.hasAttribute('aria-describedby')).toBe(false)
    }
  })
})
