// 승인 카드 — 엔진이 도구를 쓰기 전에 사람에게 묻는다. 스트리밍 답 아래에 둔다.
// 원문(도구 이름·명령·경로)은 "자세히" 로 접어 두되 전체를 볼 길을 둔다(CLAUDE.md § 화면 문구).
import { useId, useState } from 'react'
import type { ChatPermissionAnswer } from '../../../../shared/chat-permission'
import { sessionAllowLabel, sessionAllowScope, targetName, toolActivity } from '../../lib/tool-text'
import { useWorkbench } from '../../store/workbench'
import { useT } from '../../lib/i18n'

const SECONDARY =
  'focus-ring rounded-md border border-hairline px-2.5 py-1 text-callout text-foreground hover:bg-background'

export const PermissionCard = ({
  tool,
  target,
  onAnswer
}: {
  tool: string
  target: string
  onAnswer: (answer: ChatPermissionAnswer) => void
}): React.JSX.Element => {
  const t = useT()
  const id = useId()
  const [expanded, setExpanded] = useState(false)
  // 요약 줄은 문서 이름으로 말한다 — 경로(wiki/…md)는 아래 "자세히" 의 원문에만
  const pages = useWorkbench((s) => s.pages)
  const raw = `${tool}${target ? ` ${target}` : ''}`.trim()
  return (
    <div
      role="group"
      aria-labelledby={`${id}-title`}
      data-testid="chat-permission-card"
      className="rounded-lg border border-hairline bg-accent px-3 py-2"
    >
      <p id={`${id}-title`} className="text-callout text-label">
        {t.tools.permissionTitle}
      </p>
      <p className="mt-0.5 text-callout text-muted-foreground">
        {toolActivity(tool, targetName(tool, target, pages ?? []))}
      </p>
      {raw && (
        <button
          type="button"
          data-testid="chat-permission-more"
          aria-expanded={expanded}
          aria-controls={`${id}-raw`}
          onClick={() => setExpanded(!expanded)}
          className="focus-ring mt-0.5 rounded text-caption text-muted-foreground hover:text-foreground"
        >
          {expanded ? t.chatView.permission.fold : t.chatView.permission.more}
        </button>
      )}
      {expanded && (
        <p
          id={`${id}-raw`}
          data-testid="chat-permission-raw"
          className="mt-1 text-caption break-all text-muted-foreground"
        >
          {raw}
        </p>
      )}
      <div className="mt-2 flex flex-wrap gap-2">
        <button
          type="button"
          data-testid="chat-permission-allow"
          onClick={() => onAnswer('allow')}
          className="focus-ring rounded-md bg-primary px-2.5 py-1 text-callout text-primary-foreground"
        >
          {t.chatView.permission.allow}
        </button>
        <button
          type="button"
          data-testid="chat-permission-session"
          aria-describedby={`${id}-scope`}
          onClick={() => onAnswer('session')}
          className={SECONDARY}
        >
          {sessionAllowLabel(tool)}
        </button>
        <button
          type="button"
          data-testid="chat-permission-deny"
          onClick={() => onAnswer('deny')}
          className={SECONDARY}
        >
          {t.chatView.permission.deny}
        </button>
      </div>
      <p
        id={`${id}-scope`}
        data-testid="chat-permission-scope"
        className="mt-1.5 text-caption text-muted-foreground"
      >
        {sessionAllowScope(tool)}
      </p>
    </div>
  )
}
