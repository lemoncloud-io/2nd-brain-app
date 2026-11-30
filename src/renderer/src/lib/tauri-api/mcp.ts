// Claude 에 이 보관함 읽기 연결(플랜 s30) — Rust 가 실패를 종류로 주고, 문장은 사전(mcp.connect.*)으로 만든다.
// 연결 버튼(설정 화면)은 아직 없다 — 화면을 붙이는 슬라이스가 이 어댑터를 부른다. AppApi 밖이라 Electron 판에는 없다
import {
  commands,
  type McpConnectOutcome,
  type McpFailure,
  type McpTarget
} from '../../../../shared/ipc/bindings'
import { getT } from '../i18n'
import type { UserError } from '../user-error'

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
