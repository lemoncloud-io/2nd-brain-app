// 창 머리줄 오른쪽 채팅 칸 여닫기 — 접힌 채 AI 연결이 끊기면(설치 안 됨·로그인 안 됨) 점을 찍는다.
// 연결 줄은 채팅 입력 아래에 있어서 칸을 접으면 안 보인다(2026-12-08 엔진 줄 이동). 점의 풀이는 단추 설명으로 읽힌다
import { PanelRight } from 'lucide-react'
import { Button } from '../ui/button'
import { StatusDot } from './settings-section'
import { useEngineHealth } from '../../views/chat/use-engine-health'
import { useT } from '../../lib/i18n'

const ALERT_ID = 'toggle-chat-alert-text'

export const ChatToggle = ({
  open,
  onToggle
}: {
  open: boolean
  onToggle: () => void
}): React.JSX.Element => {
  const t = useT()
  const { tone, name, text } = useEngineHealth()
  const alert = !open && tone === 'warn'
  return (
    <Button
      variant="ghost"
      size="icon"
      aria-label={open ? t.shell.chatCollapse : t.shell.chatExpand}
      aria-pressed={open}
      aria-describedby={alert ? ALERT_ID : undefined}
      // 점의 뜻을 눈으로도 — 마우스를 올리면 같은 풀이가 뜬다
      title={alert ? `${name} ${text}` : undefined}
      data-testid="toggle-chat"
      onClick={onToggle}
      className="relative size-8"
    >
      <PanelRight aria-hidden />
      {alert && (
        <>
          <StatusDot className="absolute top-1.5 right-1.5 mt-0 size-1.5" tone="warn" />
          <span data-testid="toggle-chat-alert" id={ALERT_ID} className="sr-only">
            {name} {text}
          </span>
        </>
      )}
    </Button>
  )
}
