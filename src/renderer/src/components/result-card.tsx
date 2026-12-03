// 일이 끝난 뒤의 결과 카드 — 자료 넣기·위키 초안·승인이 같은 틀을 쓴다(제목·부제 = 본문, 다음 걸음 = 동작 줄).
// 화면마다 틀이 달라 같은 종류의 알림이 다른 것처럼 읽혔다(2026-12-02 UI 리뷰).
// live 영역은 본문만 — 단추까지 넣으면 화면 읽기가 매번 단추 이름까지 읽는다
import type { LucideIcon } from 'lucide-react'

export const ResultCard = ({
  testId,
  icon: Icon,
  live = true,
  actions,
  children
}: {
  testId?: string
  icon?: LucideIcon
  /** 본문을 live 영역(role=status)으로 — 안에 이미 live 영역이 있으면 끈다 */
  live?: boolean
  actions?: React.ReactNode
  children: React.ReactNode
}): React.JSX.Element => (
  <div
    data-testid={testId}
    className="flex flex-wrap items-start gap-x-3 gap-y-2 rounded-lg border border-hairline bg-elevated px-4 py-3 shadow-raised"
  >
    {Icon && <Icon aria-hidden className="mt-0.5 size-4 shrink-0 text-foreground" />}
    <div role={live ? 'status' : undefined} className="min-w-0 flex-1 basis-60">
      {children}
    </div>
    {actions && <div className="flex shrink-0 flex-wrap gap-2">{actions}</div>}
  </div>
)
