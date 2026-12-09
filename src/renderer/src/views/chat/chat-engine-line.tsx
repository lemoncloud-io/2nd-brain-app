// 입력칸 아래 AI 연결 줄(엔진 상태는 사이드바가 아니라 묻는 자리 아래에 있다, 2026-12-08).
// 연결됐거나 확인 중이면 단추 줄 맨 앞의 점 하나 — 글(연결됨 · 계정 / 확인 중)은 title·sr-only 로 남는다.
// 끊겼으면 글째 단추 줄 아래 둘째 줄로 내려간다(chat-bottom-line.tsx 의 flex-wrap). 확인 중을 점으로 두는 것은
// 처음 열 때 둘째 줄이 생겼다 사라지며 입력칸이 튀지 않게 하려는 것이다.
// 연결 상태는 use-engine-health.ts 가 시작하기와 같은 준비 상태에서 읽는다.
// 채팅 칸을 접으면 이 줄도 안 보인다 — 그때 연결이 끊긴 것은 창 머리줄 채팅 토글의 점(components/layout/chat-toggle.tsx)이 알린다.
import { StatusDot } from '../../components/layout/settings-section'
import { cn } from '../../lib/utils'
import { useEngineHealth } from './use-engine-health'

export const ChatEngineLine = (): React.JSX.Element => {
  const { tone, name, text } = useEngineHealth()
  const ok = tone !== 'warn'
  return (
    <p
      data-testid="chat-engine-line"
      data-tone={tone}
      title={`${name} ${text}`}
      className={cn(
        'flex h-6 min-w-0 items-center gap-1.5 text-micro text-muted-foreground',
        ok ? 'shrink-0 pr-0.5 pl-1.5' : 'order-last basis-full px-1.5'
      )}
    >
      <StatusDot className="mt-0 size-1.5" tone={tone} />
      <span className={ok ? 'sr-only' : 'truncate'}>
        <span className="sr-only">{name} </span>
        {text}
      </span>
    </p>
  )
}
