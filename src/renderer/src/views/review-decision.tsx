// 한 페이지의 승인·거절 단추 — 승인 목록의 행과 옆 칸의 읽는 페이지가 같이 쓴다.
import { useId } from 'react'
import { Check } from 'lucide-react'
import { Button } from '../components/ui/button'
import { useReviewDecisions } from '../store/review-decisions'
import { useT } from '../lib/i18n'

export const ReviewDecision = ({
  path,
  title,
  edited,
  testId
}: {
  path: string
  title: string
  /** 직접 고친 페이지 — 거절하면 고친 내용까지 사라져 잠근다 */
  edited: boolean
  testId: (kind: 'approve' | 'reject') => string
}): React.JSX.Element => {
  const t = useT()
  const approved = useReviewDecisions((s) => !s.rejected.has(path))
  const busy = useReviewDecisions((s) => s.busy)
  const decide = useReviewDecisions((s) => s.decide)
  const lockedId = useId()
  return (
    <div role="group" aria-label={t.review.decisionLabel(title)} className="flex shrink-0 gap-1.5">
      {/* 고른 쪽은 중립 채움 + 체크 — 주황 채움은 머리의 "위키에 넣기" 하나뿐이다.
          기본이 승인이라 주황이면 행마다 아무것도 안 한 상태가 주 행동처럼 보였다 */}
      <Button
        variant={approved ? 'secondary' : 'outline'}
        size="sm"
        className="h-7 gap-1 px-2 text-caption [&_svg]:size-3.5"
        aria-pressed={approved}
        data-testid={testId('approve')}
        disabled={busy}
        onClick={() => decide(path, true)}
      >
        {approved && <Check aria-hidden />}
        {t.review.approve}
      </Button>
      <Button
        variant={approved ? 'outline' : 'secondary'}
        size="sm"
        className="h-7 gap-1 px-2 text-caption [&_svg]:size-3.5"
        aria-pressed={!approved}
        data-testid={testId('reject')}
        disabled={busy || edited}
        title={edited ? t.review.editedLocked : undefined}
        aria-describedby={edited ? lockedId : undefined}
        onClick={() => decide(path, false)}
      >
        {!approved && <Check aria-hidden />}
        {t.review.reject}
      </Button>
      {edited && (
        <span id={lockedId} className="sr-only">
          {t.review.editedLocked}
        </span>
      )}
    </div>
  )
}
