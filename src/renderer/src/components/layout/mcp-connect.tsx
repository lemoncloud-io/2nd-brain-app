import { useState } from 'react'
import { mcpApi, type McpConnectResult, type McpTarget } from '../../lib/tauri-api/mcp'
import { useT } from '../../lib/i18n'
import { Button } from '../ui/button'
import { ErrorNote } from '../error-note'

// 설정 → 도구 서버 칸의 "Claude 에 연결" — Claude Code·Claude 앱이 이 보관함을 읽게 한다(Tauri 판만, 플랜 s34).
// 결과는 한 줄: 성공은 문장, 실패는 문장 + 접어 둔 원문. 도는 동안 두 버튼 모두 잠근다.

export const McpConnect = (): React.JSX.Element => {
  const t = useT()
  const [running, setRunning] = useState<McpTarget | null>(null)
  const [result, setResult] = useState<McpConnectResult | null>(null)

  const connect = (target: McpTarget): void => {
    setRunning(target)
    setResult(null)
    void mcpApi
      .connectClaude(target)
      .then(setResult)
      .finally(() => setRunning(null))
  }

  const buttons: Array<{ target: McpTarget; label: string }> = [
    { target: 'claude-code', label: t.mcp.connect.codeButton },
    { target: 'claude-desktop', label: t.mcp.connect.desktopButton }
  ]

  return (
    <div className="mt-3 flex flex-col gap-2" data-testid="mcp-connect">
      <p className="text-caption text-muted-foreground">{t.mcp.connect.intro}</p>
      <div className="flex flex-wrap gap-2">
        {buttons.map(({ target, label }) => (
          <Button
            key={target}
            size="sm"
            variant="outline"
            disabled={running !== null}
            data-testid={`mcp-connect:${target}`}
            onClick={() => connect(target)}
          >
            {running === target ? t.mcp.connect.connecting : label}
          </Button>
        ))}
      </div>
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
