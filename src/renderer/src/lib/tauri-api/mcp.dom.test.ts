// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { messages } from '../../../../shared/i18n'
import type { McpFailure } from '../../../../shared/ipc/bindings'
import { mcpApi, mcpFailureText } from './mcp'

const ko = messages('ko')

describe('Tauri Claude 연결 어댑터', () => {
  let reply: (args: Record<string, unknown>) => unknown

  beforeEach(() => {
    mockIPC((cmd, args) => {
      if (cmd !== 'mcp_connect') throw new Error(`unexpected ${cmd}`)
      return reply((args ?? {}) as Record<string, unknown>)
    })
  })

  afterEach(() => clearMocks())

  it('대상을 넘기고 연결·이미 연결을 사전 문장으로', async () => {
    const seen: unknown[] = []
    reply = (args) => {
      seen.push(args.target)
      return { status: 'connected', target: args.target, changed: args.target === 'claude-code' }
    }
    expect(await mcpApi.connectClaude('claude-code')).toEqual({
      ok: true,
      text: ko.mcp.connect.connectedCode
    })
    expect(await mcpApi.connectClaude('claude-desktop')).toEqual({
      ok: true,
      text: ko.mcp.connect.already
    })
    expect(seen).toEqual(['claude-code', 'claude-desktop'])
  })

  it('실패는 문장 + 접어 둔 원문, 명령 자체가 실패해도 문장', async () => {
    reply = () => ({ status: 'failed', reason: { kind: 'bad-config', detail: 'line 1' } })
    expect(await mcpApi.connectClaude('claude-desktop')).toEqual({
      ok: false,
      error: { text: ko.mcp.connect.badConfig, detail: 'line 1' }
    })
    reply = () => {
      throw new Error('boom')
    }
    const out = await mcpApi.connectClaude('claude-code')
    expect(out.ok).toBe(false)
  })

  it.each<[McpFailure, string]>([
    [{ kind: 'no-vault' }, ko.mcp.connect.noVault],
    [{ kind: 'no-server' }, ko.mcp.connect.noServer],
    [{ kind: 'no-claude' }, ko.mcp.connect.noClaude],
    [{ kind: 'no-desktop' }, ko.mcp.connect.noDesktop],
    [{ kind: 'write-failed', detail: 'x' }, ko.mcp.connect.writeFailed],
    [{ kind: 'cli-failed', detail: 'x' }, ko.mcp.connect.cliFailed]
  ])('%o → 문장', (reason, text) => {
    expect(mcpFailureText(reason).text).toBe(text)
  })
})
