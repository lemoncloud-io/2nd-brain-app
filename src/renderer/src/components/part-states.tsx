// 쓸 때 받는 조각(lazy-part)의 받는 중·못 받음 화면.
import { useEffect, useState } from 'react'
import { Unplug } from 'lucide-react'
import { EmptyState } from './layout/view'
import { useT } from '../lib/i18n'
import { errorLine } from '../lib/user-error'

/** 이보다 빨리 받으면 안내를 띄우지 않는다 — PC 안의 파일이라 보통 몇 ms 라, 바로 띄우면 한 줄이 번쩍였다 사라진다 */
export const PART_LOADING_DELAY_MS = 200

export const PartLoading = (): React.JSX.Element => {
  const t = useT()
  const [late, setLate] = useState(false)
  useEffect(() => {
    const timer = setTimeout(() => setLate(true), PART_LOADING_DELAY_MS)
    return () => clearTimeout(timer)
  }, [])
  // 알림 자리는 처음부터 두고 글만 늦게 채운다 — 화면 읽기 프로그램이 채워진 글을 읽는다
  return (
    <p role="status" data-testid="part-loading" className="p-6 text-caption text-muted-foreground">
      {late ? t.preview.loading : null}
    </p>
  )
}

export const PartFailed = ({
  error,
  onRetry
}: {
  error: Error
  onRetry: () => void
}): React.JSX.Element => {
  const t = useT()
  return (
    <div
      role="alert"
      data-testid="part-failed"
      className="flex min-h-0 flex-1 flex-col justify-center"
    >
      <EmptyState
        icon={Unplug}
        title={t.common.partFailed}
        description={t.common.partFailedHint}
        detail={errorLine(error.cause, t.common.partFailed)}
        action={{ label: t.common.partRetry, testId: 'part-retry', onClick: onRetry }}
      />
    </div>
  )
}
