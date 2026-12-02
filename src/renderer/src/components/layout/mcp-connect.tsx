import { useEffect, useState } from 'react'
import {
  mcpApi,
  type McpConnectResult,
  type McpConnections,
  type McpLink,
  type McpTarget
} from '../../lib/tauri-api/mcp'
import { getT, useT } from '../../lib/i18n'
import { Button } from '../ui/button'
import { ErrorNote } from '../error-note'

// 설정의 "다른 AI 에서 이 보관함 쓰기" 칸 — Claude Code·Claude 앱·Codex 가 이 보관함을 읽게 한다(Tauri 판만, 플랜 s34).
// AI 마다 한 줄: 지금 연결(이 보관함·다른 보관함·없음·설치 안 됨)과 그에 맞는 버튼. 결과는 한 줄 —
// 성공은 문장, 실패는 문장 + 접어 둔 원문. 하나가 도는 동안 모든 버튼을 잠근다.

const TARGETS: McpTarget[] = ['claude-code', 'claude-desktop', 'codex']

type Action = 'connect' | 'disconnect'

const folderName = (path: string): string => path.split(/[\\/]/).filter(Boolean).pop() ?? path

/** 한 줄에 보일 것 — 상태 문장, 연결 버튼 문구(없으면 버튼 없음), 끊기 버튼 여부 */
const view = (
  link: McpLink | undefined
): { text: string; connect: string | null; disconnect: boolean } => {
  const t = getT().mcp.connect
  switch (link?.state) {
    case 'this':
      return { text: t.stateThis, connect: null, disconnect: true }
    case 'other':
      return link.vault
        ? { text: t.stateOther(folderName(link.vault)), connect: t.switchButton, disconnect: true }
        : { text: t.stateStale, connect: t.reconnectButton, disconnect: true }
    case 'not-installed':
      return { text: t.stateMissing, connect: null, disconnect: false }
    case 'unreadable':
      return { text: t.stateUnreadable, connect: t.connectButton, disconnect: false }
    default:
      return { text: t.stateAbsent, connect: t.connectButton, disconnect: false }
  }
}

export const McpConnect = (): React.JSX.Element => {
  const t = useT()
  const [links, setLinks] = useState<McpConnections | null>(null)
  const [running, setRunning] = useState<{ target: McpTarget; action: Action } | null>(null)
  const [result, setResult] = useState<McpConnectResult | null>(null)

  const refresh = (): Promise<void> => mcpApi.connections().then(setLinks)

  useEffect(() => {
    void refresh()
  }, [])

  const run = (target: McpTarget, action: Action): void => {
    setRunning({ target, action })
    setResult(null)
    const call = action === 'connect' ? mcpApi.connect : mcpApi.disconnect
    void call(target)
      .then((out) => {
        setResult(out)
        return refresh()
      })
      .finally(() => setRunning(null))
  }

  return (
    <div className="flex flex-col gap-2" data-testid="mcp-connect">
      <p className="text-caption text-muted-foreground">{t.mcp.connect.intro}</p>
      <ul className="flex flex-col divide-y divide-hairline">
        {TARGETS.map((target) => {
          const link = links?.[target]
          const shown = view(link)
          const busy = running?.target === target ? running.action : null
          return (
            <li
              key={target}
              className="flex min-w-0 items-center gap-3 py-2"
              data-testid={`mcp-link:${target}`}
            >
              <div className="min-w-0 flex-1">
                <p className="text-callout">{t.mcp.connect.targets[target]}</p>
                <p
                  className="truncate text-caption text-muted-foreground"
                  data-testid={`mcp-link-state:${target}`}
                  title={link?.state === 'other' ? (link.vault ?? undefined) : undefined}
                >
                  {links === null ? t.mcp.connect.checking : shown.text}
                </p>
              </div>
              {shown.connect !== null && (
                <Button
                  size="sm"
                  variant="outline"
                  disabled={links === null || running !== null}
                  data-testid={`mcp-connect:${target}`}
                  onClick={() => run(target, 'connect')}
                >
                  {busy === 'connect' ? t.mcp.connect.connecting : shown.connect}
                </Button>
              )}
              {shown.disconnect && (
                <Button
                  size="sm"
                  variant="ghost"
                  disabled={running !== null}
                  data-testid={`mcp-disconnect:${target}`}
                  onClick={() => run(target, 'disconnect')}
                >
                  {busy === 'disconnect'
                    ? t.mcp.connect.disconnecting
                    : t.mcp.connect.disconnectButton}
                </Button>
              )}
            </li>
          )
        })}
      </ul>
      {result?.ok === true && (
        <p
          role="status"
          className="text-caption text-muted-foreground"
          data-testid="mcp-connect-ok"
        >
          {result.text}
        </p>
      )}
      {result?.ok === false && <ErrorNote error={result.error} testId="mcp-connect-error" />}
    </div>
  )
}
