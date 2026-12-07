import { cn } from '../lib/utils'
import { Button } from './ui/button'
import type { UserError } from '../lib/user-error'
import { useT } from '../lib/i18n'

/**
 * 오류 한 줄 + 다음 할 일 하나(있으면 단추) + 접어 둔 원문. 문장은 무엇이 안 됐는지 말하고, 원문은 도움을 청할 때만 편다.
 * 원문이 없으면 문장만 그린다.
 */
export const ErrorNote = ({
  error,
  testId,
  className,
  action
}: {
  error: UserError
  testId?: string
  className?: string
  /** 바로 할 수 있는 다음 할 일 — 다시 저장·다시 불러오기 */
  action?: { label: string; onClick: () => void; testId?: string; disabled?: boolean }
}): React.JSX.Element => {
  return (
    <div
      role="alert"
      data-testid={testId}
      className={cn('text-caption text-destructive', className)}
    >
      <p className="min-w-0 wrap-anywhere">{error.text}</p>
      {action && (
        <Button
          variant="outline"
          size="sm"
          // 오류 줄의 빨강을 물려받지 않게 — 단추는 보통 글자색
          className="mt-1 text-foreground"
          data-testid={action.testId}
          disabled={action.disabled}
          onClick={action.onClick}
        >
          {action.label}
        </Button>
      )}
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
