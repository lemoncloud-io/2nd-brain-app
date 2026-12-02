// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { messages } from '../../../../shared/i18n'
import type { McpFailure } from '../../../../shared/ipc/bindings'
import { mcpApi, mcpFailureText } from './mcp'

const ko = messages('ko')

describe('Tauri 다른 AI 연결 어댑터', () => {
  let reply: (cmd: string, args: Record<string, unknown>) => unknown

  beforeEach(() => {
    mockIPC((cmd, args) => reply(cmd, (args ?? {}) as Record<string, unknown>))
  })

  afterEach(() => clearMocks())

  it('대상을 넘기고 연결·이미 연결을 사전 문장으로', async () => {
    const seen: unknown[] = []
    reply = (cmd, args) => {
      expect(cmd).toBe('mcp_connect')
      seen.push(args.target)
      return { status: 'connected', target: args.target, changed: args.target !== 'claude-desktop' }
    }
    expect(await mcpApi.connect('claude-code')).toEqual({
      ok: true,
      text: ko.mcp.connect.connected['claude-code']
    })
    expect(await mcpApi.connect('claude-desktop')).toEqual({
      ok: true,
      text: ko.mcp.connect.already
    })
    expect(await mcpApi.connect('codex')).toEqual({
      ok: true,
      text: ko.mcp.connect.connected.codex
    })
    expect(seen).toEqual(['claude-code', 'claude-desktop', 'codex'])
  })

  it('실패는 문장 + 접어 둔 원문, 명령 자체가 실패해도 문장', async () => {
    reply = () => ({ status: 'failed', reason: { kind: 'bad-config', detail: 'line 1' } })
    expect(await mcpApi.connect('claude-desktop')).toEqual({
      ok: false,
      error: { text: ko.mcp.connect.badConfig, detail: 'line 1' }
    })
    reply = () => {
      throw new Error('boom')
    }
    const out = await mcpApi.connect('claude-code')
    expect(out.ok).toBe(false)
  })

  it('끊기는 그 AI 이름으로 문장을, CLI 실패는 그 AI 이름과 원문을', async () => {
    reply = (cmd, args) => {
      expect(cmd).toBe('mcp_disconnect')
      return args.target === 'codex'
        ? { status: 'disconnected', target: 'codex' }
        : { status: 'failed', reason: { kind: 'cli-failed', detail: 'exit 1' } }
    }
    expect(await mcpApi.disconnect('codex')).toEqual({
      ok: true,
      text: ko.mcp.connect.disconnected('Codex')
    })
    expect(await mcpApi.disconnect('claude-code')).toEqual({
      ok: false,
      error: { text: ko.mcp.connect.cliFailed('Claude Code'), detail: 'exit 1' }
    })
  })

  it('연결 목록은 대상별로 묶고, 읽지 못하면 빈 객체', async () => {
    reply = () => [
      { target: 'claude-code', link: { state: 'this' } },
      { target: 'codex', link: { state: 'other', vault: '/v/b' } }
    ]
    expect(await mcpApi.connections()).toEqual({
      'claude-code': { state: 'this' },
      codex: { state: 'other', vault: '/v/b' }
    })
    reply = () => {
      throw new Error('boom')
    }
    expect(await mcpApi.connections()).toEqual({})
  })

  it.each<[McpFailure, string]>([
    [{ kind: 'no-vault' }, ko.mcp.connect.noVault],
    [{ kind: 'no-server' }, ko.mcp.connect.noServer],
    [{ kind: 'no-claude' }, ko.mcp.connect.noClaude],
    [{ kind: 'no-codex' }, ko.mcp.connect.noCodex],
    [{ kind: 'no-desktop' }, ko.mcp.connect.noDesktop],
    [{ kind: 'write-failed', detail: 'x' }, ko.mcp.connect.writeFailed],
    [{ kind: 'cli-failed', detail: 'x' }, ko.mcp.connect.cliFailed('Codex')]
  ])('%o → 문장', (reason, text) => {
    expect(mcpFailureText(reason, 'codex').text).toBe(text)
  })
})
