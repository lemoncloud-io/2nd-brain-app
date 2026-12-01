// Claude 에 이 보관함 읽기 연결(플랜 s30) — Rust 가 실패를 종류로 주고, 문장은 사전(mcp.connect.*)으로 만든다.
// 연결 버튼은 설정 화면 MCP 칸(components/layout/mcp-connect.tsx)이 부른다. AppApi 밖이라 Electron 판에는 없다.
// 같은 파일에 MCP 서버 목록 읽기·저장·연결 시험(플랜 s34) — 시험 실패는 종류로 오고 문장은 옛 판 사전 키로 만든다
import type { AppApi } from '../../../../shared/ipc-contract'
import {
  commands,
  type McpConnectOutcome,
  type McpFailure,
  type McpProbeOutcome,
  type McpTarget,
  type ProbeFailure
} from '../../../../shared/ipc/bindings'
import { getT } from '../i18n'
import type { UserError } from '../user-error'

export type { McpTarget }
export type McpConnectResult = { ok: true; text: string } | { ok: false; error: UserError }

/** 연결하지 못한 이유 → 문장 + 접어 둘 원문 */
export const mcpFailureText = (reason: McpFailure): UserError => {
  const t = getT().mcp.connect
  switch (reason.kind) {
    case 'no-vault':
      return { text: t.noVault, detail: null }
    case 'no-server':
      return { text: t.noServer, detail: null }
    case 'no-claude':
      return { text: t.noClaude, detail: null }
    case 'no-desktop':
      return { text: t.noDesktop, detail: null }
    case 'bad-config':
      return { text: t.badConfig, detail: reason.detail }
    case 'write-failed':
      return { text: t.writeFailed, detail: reason.detail }
    case 'cli-failed':
      return { text: t.cliFailed, detail: reason.detail }
  }
}

export const mcpConnectText = (outcome: McpConnectOutcome): McpConnectResult => {
  if (outcome.status === 'failed') return { ok: false, error: mcpFailureText(outcome.reason) }
  const t = getT().mcp.connect
  if (!outcome.changed) return { ok: true, text: t.already }
  return {
    ok: true,
    text: outcome.target === 'claude-code' ? t.connectedCode : t.connectedDesktop
  }
}

export const mcpApi = {
  /** Claude Code 또는 Claude 앱이 이 보관함을 읽게 등록한다 */
  connectClaude: async (target: McpTarget): Promise<McpConnectResult> => {
    try {
      return mcpConnectText(await commands.mcpConnect(target))
    } catch (err) {
      return { ok: false, error: { text: getT().mcp.connect.failed, detail: String(err) } }
    }
  }
}

/** 연결 시험 실패 종류 → 문장 */
export const probeFailureText = (why: ProbeFailure): string => {
  const t = getT().engineMain.mcp
  switch (why.kind) {
    case 'url-timeout':
      return t.urlTimeout
    case 'unreachable':
      return t.unreachable
    case 'spawn-failed':
      return t.spawnFailed
    case 'command-timeout':
      return t.commandTimeout
    case 'bad-reply':
      return t.badReply
    case 'exited':
      return t.exited
  }
}

export const probeOutcomeResult = (
  outcome: McpProbeOutcome
): { ok: true } | { ok: false; reason: string } => {
  const t = getT().mainErrors
  switch (outcome.status) {
    case 'ok':
      return { ok: true }
    case 'no-name':
      return { ok: false, reason: t.pickServerFailed }
    case 'not-saved':
      return { ok: false, reason: t.serverNotSaved }
    case 'failed':
      return { ok: false, reason: probeFailureText(outcome.reason) }
  }
}

export const mcpSettingsApi = {
  getMcpServers: () => commands.mcpGetServers(),
  // 모양을 믿지 않는 입력이라 JSON 글로 보낸다 — Rust 가 정리해 저장한 값을 돌려준다
  setMcpServers: (servers) => commands.mcpSetServers(JSON.stringify(servers)),
  probeMcpServer: async (name) => probeOutcomeResult(await commands.mcpProbeServer(name))
} satisfies Pick<AppApi, 'getMcpServers' | 'setMcpServers' | 'probeMcpServer'>
