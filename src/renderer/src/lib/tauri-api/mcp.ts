// 다른 AI(Claude Code·Claude 앱·Codex)에 이 보관함 읽기 연결(플랜 s30) — Rust 가 실패를 종류로 주고, 문장은 사전(mcp.connect.*)으로 만든다.
// 연결 칸은 설정 화면 MCP 칸(components/layout/mcp-connect.tsx)이 부른다. AppApi 밖이라 Electron 판에는 없다.
// 같은 파일에 MCP 서버 목록 읽기·저장·연결 시험(플랜 s34) — 시험 실패는 종류로 오고 문장은 옛 판 사전 키로 만든다
import type { AppApi } from '../../../../shared/ipc-contract'
import {
  commands,
  type McpConnectOutcome,
  type McpDisconnectOutcome,
  type McpFailure,
  type McpLink,
  type McpProbeOutcome,
  type McpTarget,
  type ProbeFailure
} from '../../../../shared/ipc/bindings'
import { getT } from '../i18n'
import type { UserError } from '../user-error'

export type { McpLink, McpTarget }
export type McpConnectResult = { ok: true; text: string } | { ok: false; error: UserError }
export type McpConnections = Partial<Record<McpTarget, McpLink>>

/** 연결·끊기를 하지 못한 이유 → 문장 + 접어 둘 원문 */
export const mcpFailureText = (reason: McpFailure, target: McpTarget): UserError => {
  const t = getT().mcp.connect
  switch (reason.kind) {
    case 'no-vault':
      return { text: t.noVault, detail: null }
    case 'no-server':
      return { text: t.noServer, detail: null }
    case 'no-claude':
      return { text: t.noClaude, detail: null }
    case 'no-codex':
      return { text: t.noCodex, detail: null }
    case 'no-desktop':
      return { text: t.noDesktop, detail: null }
    case 'bad-config':
      return { text: t.badConfig, detail: reason.detail }
    case 'write-failed':
      return { text: t.writeFailed, detail: reason.detail }
    case 'cli-failed':
      return { text: t.cliFailed(t.targets[target]), detail: reason.detail }
  }
}

type Outcome = McpConnectOutcome | McpDisconnectOutcome

/** 연결·끊기 결과 → 한 줄 — 실패는 그 AI 이름을 넣은 사전 문장 */
export const mcpOutcomeText = (outcome: Outcome, target: McpTarget): McpConnectResult => {
  if (outcome.status === 'failed')
    return { ok: false, error: mcpFailureText(outcome.reason, target) }
  const t = getT().mcp.connect
  if (outcome.status === 'disconnected')
    return { ok: true, text: t.disconnected(t.targets[target]) }
  return { ok: true, text: outcome.changed ? t.connected[target] : t.already }
}

/** 명령 자체가 실패해도(IPC 오류) 문장 하나로 */
const guarded =
  (call: (target: McpTarget) => Promise<Outcome>) =>
  async (target: McpTarget): Promise<McpConnectResult> => {
    try {
      return mcpOutcomeText(await call(target), target)
    } catch (err) {
      return { ok: false, error: { text: getT().mcp.connect.failed, detail: String(err) } }
    }
  }

export const mcpApi = {
  /** 그 AI 가 이 보관함을 읽게 등록한다 */
  connect: guarded(commands.mcpConnect),
  /** 그 AI 에서 보관함 연결을 뺀다 */
  disconnect: guarded(commands.mcpDisconnect),
  /** AI 마다 지금 연결 — 읽지 못하면 빈 객체(칸은 연결 버튼만 보인다) */
  connections: async (): Promise<McpConnections> => {
    try {
      const list = await commands.mcpConnections()
      return Object.fromEntries(list.map((c) => [c.target, c.link]))
    } catch {
      return {}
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
