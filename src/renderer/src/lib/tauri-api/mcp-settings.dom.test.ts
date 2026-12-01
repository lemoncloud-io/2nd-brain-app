// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { messages } from '../../../../shared/i18n'
import { mcpSettingsApi } from './mcp'

const ko = messages('ko')

describe('Tauri MCP 서버 설정 어댑터', () => {
  const calls: Array<[string, unknown]> = []
  let reply: (cmd: string) => unknown

  beforeEach(() => {
    calls.length = 0
    mockIPC((cmd, args) => {
      calls.push([cmd, args])
      return reply(cmd)
    })
  })

  afterEach(() => clearMocks())

  it('목록을 읽고, 저장은 JSON 글로 보내 저장된 값을 돌려받는다', async () => {
    const saved = [
      { name: 'a', enabled: true, kind: 'stdio', command: 'x', args: [], env: {}, url: '' }
    ]
    reply = () => saved
    expect(await mcpSettingsApi.getMcpServers()).toEqual(saved)
    expect(await mcpSettingsApi.setMcpServers(saved as never)).toEqual(saved)
    expect(calls[1]).toEqual(['mcp_set_servers', { serversJson: JSON.stringify(saved) }])
  })

  it.each([
    [{ status: 'ok' }, { ok: true }],
    [{ status: 'no-name' }, { ok: false, reason: ko.mainErrors.pickServerFailed }],
    [{ status: 'not-saved' }, { ok: false, reason: ko.mainErrors.serverNotSaved }],
    [
      { status: 'failed', reason: { kind: 'command-timeout' } },
      { ok: false, reason: ko.engineMain.mcp.commandTimeout }
    ],
    [
      { status: 'failed', reason: { kind: 'url-timeout' } },
      { ok: false, reason: ko.engineMain.mcp.urlTimeout }
    ],
    [
      { status: 'failed', reason: { kind: 'unreachable' } },
      { ok: false, reason: ko.engineMain.mcp.unreachable }
    ],
    [
      { status: 'failed', reason: { kind: 'spawn-failed' } },
      { ok: false, reason: ko.engineMain.mcp.spawnFailed }
    ],
    [
      { status: 'failed', reason: { kind: 'bad-reply' } },
      { ok: false, reason: ko.engineMain.mcp.badReply }
    ],
    [
      { status: 'failed', reason: { kind: 'exited' } },
      { ok: false, reason: ko.engineMain.mcp.exited }
    ]
  ])('시험 결과 %j → 옛 판 모양과 문장', async (outcome, want) => {
    reply = () => outcome
    expect(await mcpSettingsApi.probeMcpServer('s')).toEqual(want)
    expect(calls[0]).toEqual(['mcp_probe_server', { name: 's' }])
  })
})
