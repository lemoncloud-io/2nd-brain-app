import { cn } from '../lib/utils'
import type { UserError } from '../lib/user-error'
import { useT } from '../lib/i18n'

/**
 * 오류 한 줄 + 접어 둔 원문. 문장은 사용자가 할 일을 말하고, 원문은 도움을 청할 때만 편다.
 * 원문이 없으면 문장만 그린다.
 */
export const ErrorNote = ({
  error,
  testId,
  className
}: {
  error: UserError
  testId?: string
  className?: string
}): React.JSX.Element => {
  return (
    <div
      role="alert"
      data-testid={testId}
      className={cn('text-caption text-destructive', className)}
    >
      <p className="min-w-0 wrap-anywhere">{error.text}</p>
      <ErrorDetail detail={error.detail} />
    </div>
  )
}

/** 접어 둔 원문만 — 오류 문장을 제목처럼 크게 그리는 자리(빈 상태·엿보기)가 문장 아래에 단다 */
export const ErrorDetail = ({
  detail,
  className
}: {
  detail: string | null | undefined
  className?: string
}): React.JSX.Element | null => {
  const t = useT()
  if (!detail) return null
  return (
    <details className={cn('mt-1 text-caption', className)}>
      <summary className="focus-ring text-muted-foreground cursor-pointer rounded-sm">
        {t.shell.details}
      </summary>
      <pre className="text-muted-foreground mt-1 overflow-x-auto text-left whitespace-pre-wrap">
        {detail}
      </pre>
    </details>
  )
}
