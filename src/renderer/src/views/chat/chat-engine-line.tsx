// 입력칸 아래 AI 연결 줄(Onlook 레퍼런스 — 엔진 상태는 사이드바가 아니라 묻는 자리 아래에 있다, 2026-12-08).
// 연결 상태는 use-engine-health.ts 가 시작하기와 같은 준비 상태에서 읽는다.
// 채팅 칸을 접으면 이 줄도 안 보인다 — 그때 연결이 끊긴 것은 창 머리줄 채팅 토글의 점(components/layout/chat-toggle.tsx)이 알린다.
import { StatusDot } from '../../components/layout/settings-section'
import { useEngineHealth } from './use-engine-health'

export const ChatEngineLine = (): React.JSX.Element => {
  const { tone, name, text } = useEngineHealth()
  return (
    <p
      data-testid="chat-engine-line"
      data-tone={tone}
      title={`${name} ${text}`}
      className="flex h-6 min-w-0 flex-1 items-center gap-1.5 px-1.5 text-micro text-muted-foreground"
    >
      <StatusDot className="mt-0 size-1.5" tone={tone} />
      <span className="truncate">
        <span className="sr-only">{name} </span>
        {text}
      </span>
    </p>
  )
}
