// @vitest-environment jsdom
// "다른 AI 에 연결" — AI 마다 지금 연결을 읽어 상태·버튼을 고르고, 누르면 연결·끊기 뒤 다시 읽는다.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { messages } from '../../../../shared/i18n'
import type { McpConnectResult, McpConnections } from '../../lib/tauri-api/mcp'
import { McpConnect } from './mcp-connect'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const connect = vi.fn<(target: string) => Promise<McpConnectResult>>()
const disconnect = vi.fn<(target: string) => Promise<McpConnectResult>>()
const connections = vi.fn<() => Promise<McpConnections>>()
vi.mock('../../lib/tauri-api/mcp', () => ({
  mcpApi: {
    connect: (target: string) => connect(target),
    disconnect: (target: string) => disconnect(target),
    connections: () => connections()
  }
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

const q = (c: HTMLElement, id: string): HTMLButtonElement | null =>
  c.querySelector(`[data-testid="${id}"]`)
const stateOf = (c: HTMLElement, target: string): string | null | undefined =>
  q(c, `mcp-link-state:${target}`)?.textContent

beforeEach(() => {
  connect.mockReset()
  disconnect.mockReset()
  connections.mockReset()
})
afterEach(async () => {
  for (const root of roots.splice(0)) await act(async () => root.unmount())
  document.body.innerHTML = ''
})

describe('McpConnect', () => {
  it('AI 마다 지금 연결에 맞는 상태와 버튼을 보인다', async () => {
    connections.mockResolvedValueOnce({
      'claude-code': { state: 'this' },
      'claude-desktop': { state: 'stale' },
      codex: { state: 'not-installed' }
    })
    const c = await mount()
    expect(stateOf(c, 'claude-code')).toBe(ko.mcp.connect.stateThis)
    expect(q(c, 'mcp-connect:claude-code')).toBeNull()
    expect(q(c, 'mcp-disconnect:claude-code')).not.toBeNull()

    expect(stateOf(c, 'claude-desktop')).toBe(ko.mcp.connect.stateStale)
    expect(q(c, 'mcp-connect:claude-desktop')?.textContent).toBe(ko.mcp.connect.reconnectButton)
    expect(q(c, 'mcp-disconnect:claude-desktop')).not.toBeNull()

    expect(stateOf(c, 'codex')).toBe(ko.mcp.connect.stateMissing)
    expect(q(c, 'mcp-connect:codex')).toBeNull()
    expect(q(c, 'mcp-disconnect:codex')).toBeNull()
  })

  it('등록이 없거나 못 읽으면 연결을 보인다', async () => {
    connections.mockResolvedValueOnce({
      'claude-code': { state: 'absent' },
      'claude-desktop': { state: 'unreadable', detail: 'x' }
    })
    const c = await mount()
    expect(stateOf(c, 'claude-code')).toBe(ko.mcp.connect.stateAbsent)
    expect(q(c, 'mcp-connect:claude-code')?.textContent).toBe(ko.mcp.connect.connectButton)
    expect(q(c, 'mcp-disconnect:claude-code')).toBeNull()
    expect(stateOf(c, 'claude-desktop')).toBe(ko.mcp.connect.stateUnreadable)
    expect(q(c, 'mcp-connect:claude-desktop')?.textContent).toBe(ko.mcp.connect.connectButton)
    expect(stateOf(c, 'codex')).toBe(ko.mcp.connect.stateAbsent)
  })

  it('연결하면 결과 문장을 보이고 상태를 다시 읽는다', async () => {
    connections
      .mockResolvedValueOnce({ codex: { state: 'absent' } })
      .mockResolvedValueOnce({ codex: { state: 'this' } })
    connect.mockResolvedValueOnce({ ok: true, text: ko.mcp.connect.connected.codex })
    const c = await mount()
    await act(async () => q(c, 'mcp-connect:codex')?.click())
    expect(connect).toHaveBeenLastCalledWith('codex')
    expect(q(c, 'mcp-connect-ok')?.textContent).toBe(ko.mcp.connect.connected.codex)
    expect(stateOf(c, 'codex')).toBe(ko.mcp.connect.stateThis)
    expect(q(c, 'mcp-disconnect:codex')).not.toBeNull()
  })

  it('끊기 실패면 실패 문장과 접어 둔 원문을 보인다', async () => {
    connections.mockResolvedValue({ 'claude-code': { state: 'this' } })
    disconnect.mockResolvedValueOnce({
      ok: false,
      error: { text: ko.mcp.connect.cliFailed('Claude Code'), detail: 'exit 1' }
    })
    const c = await mount()
    await act(async () => q(c, 'mcp-disconnect:claude-code')?.click())
    expect(disconnect).toHaveBeenLastCalledWith('claude-code')
    const note = q(c, 'mcp-connect-error')
    expect(note?.textContent).toContain(ko.mcp.connect.cliFailed('Claude Code'))
    expect(note?.querySelector('details pre')?.textContent).toBe('exit 1')
    expect(q(c, 'mcp-connect-ok')).toBeNull()
  })

  it('도는 동안 모든 버튼이 잠기고 끝나면 풀린다', async () => {
    connections.mockResolvedValue({})
    let done: (r: McpConnectResult) => void = () => undefined
    connect.mockReturnValueOnce(new Promise((resolve) => (done = resolve)))
    const c = await mount()
    await act(async () => q(c, 'mcp-connect:claude-code')?.click())
    expect(q(c, 'mcp-connect:claude-code')?.disabled).toBe(true)
    expect(q(c, 'mcp-connect:claude-desktop')?.disabled).toBe(true)
    expect(q(c, 'mcp-connect:claude-code')?.textContent).toBe(ko.mcp.connect.connecting)
    await act(async () => done({ ok: true, text: ko.mcp.connect.already }))
    expect(q(c, 'mcp-connect:claude-code')?.disabled).toBe(false)
    expect(q(c, 'mcp-connect:claude-desktop')?.disabled).toBe(false)
  })
})
