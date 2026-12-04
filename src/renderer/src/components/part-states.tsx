// 쓸 때 받는 조각(lazy-part)의 받는 중·못 받음 화면.
import { Unplug } from 'lucide-react'
import { EmptyState } from './layout/view'
import { useT } from '../lib/i18n'
import { errorLine } from '../lib/user-error'

export const PartLoading = (): React.JSX.Element => {
  const t = useT()
  return (
    <p role="status" data-testid="part-loading" className="p-6 text-caption text-muted-foreground">
      {t.preview.loading}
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
