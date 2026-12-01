// @vitest-environment jsdom
// "Claude 에 연결" — 누른 대상으로 connectClaude 를 부르고, 도는 동안 잠그고, 성공·실패 문장을 보인다.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { messages } from '../../../../shared/i18n'
import type { McpConnectResult } from '../../lib/tauri-api/mcp'
import { McpConnect } from './mcp-connect'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const connectClaude = vi.fn<(target: string) => Promise<McpConnectResult>>()
vi.mock('../../lib/tauri-api/mcp', () => ({
  mcpApi: { connectClaude: (target: string) => connectClaude(target) }
}))

const ko = messages('ko')
const roots: Root[] = []

const mount = async (): Promise<HTMLElement> => {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  await act(async () => root.render(<McpConnect />))
  return container
}

const button = (c: HTMLElement, target: string): HTMLButtonElement =>
  c.querySelector(`[data-testid="mcp-connect:${target}"]`) as HTMLButtonElement

beforeEach(() => connectClaude.mockReset())
afterEach(async () => {
  for (const root of roots.splice(0)) await act(async () => root.unmount())
  document.body.innerHTML = ''
})

describe('McpConnect', () => {
  it('Claude Code 버튼은 claude-code, Claude 앱 버튼은 claude-desktop 으로 부르고 성공 문장을 보인다', async () => {
    connectClaude.mockResolvedValueOnce({ ok: true, text: ko.mcp.connect.connectedCode })
    const c = await mount()
    await act(async () => button(c, 'claude-code').click())
    expect(connectClaude).toHaveBeenLastCalledWith('claude-code')
    expect(c.querySelector('[data-testid="mcp-connect-ok"]')?.textContent).toBe(
      ko.mcp.connect.connectedCode
    )

    connectClaude.mockResolvedValueOnce({ ok: true, text: ko.mcp.connect.connectedDesktop })
    await act(async () => button(c, 'claude-desktop').click())
    expect(connectClaude).toHaveBeenLastCalledWith('claude-desktop')
    expect(c.querySelector('[data-testid="mcp-connect-ok"]')?.textContent).toBe(
      ko.mcp.connect.connectedDesktop
    )
  })

  it('실패면 실패 문장과 접어 둔 원문을 보인다', async () => {
    connectClaude.mockResolvedValueOnce({
      ok: false,
      error: { text: ko.mcp.connect.badConfig, detail: 'line 1' }
    })
    const c = await mount()
    await act(async () => button(c, 'claude-desktop').click())
    const note = c.querySelector('[data-testid="mcp-connect-error"]')
    expect(note?.textContent).toContain(ko.mcp.connect.badConfig)
    expect(note?.querySelector('details pre')?.textContent).toBe('line 1')
    expect(c.querySelector('[data-testid="mcp-connect-ok"]')).toBeNull()
  })

  it('도는 동안 두 버튼이 잠기고 끝나면 풀린다', async () => {
    let done: (r: McpConnectResult) => void = () => undefined
    connectClaude.mockReturnValueOnce(new Promise((resolve) => (done = resolve)))
    const c = await mount()
    await act(async () => button(c, 'claude-code').click())
    expect(button(c, 'claude-code').disabled).toBe(true)
    expect(button(c, 'claude-desktop').disabled).toBe(true)
    expect(button(c, 'claude-code').textContent).toBe(ko.mcp.connect.connecting)
    await act(async () => done({ ok: true, text: ko.mcp.connect.already }))
    expect(button(c, 'claude-code').disabled).toBe(false)
    expect(button(c, 'claude-desktop').disabled).toBe(false)
  })
})
