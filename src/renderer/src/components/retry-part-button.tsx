// 쓸 때 받는 작은 조각(채팅 맨 아래 단추·"+" 메뉴)을 못 받았을 때 그 자리에 서는 "다시 불러오기" 아이콘 단추.
// 말없이 사라지면 단추가 없는 이유를 모른다 — 누르면 lazyPart 가 새로 받아 온다(못 받은 일은 lazyPart 경계가 기록한다)
import { RotateCw } from 'lucide-react'
import { useT } from '../lib/i18n'
import { cn } from '../lib/utils'

export const RetryPartButton = ({
  onRetry,
  className
}: {
  onRetry: () => void
  className?: string
}): React.JSX.Element => {
  const t = useT()
  return (
    <button
      type="button"
      data-testid="part-retry"
      aria-label={t.chatView.partRetry}
      title={t.chatView.partRetry}
      onClick={onRetry}
      className={cn(
        'focus-ring flex size-6 shrink-0 items-center justify-center rounded-sm text-muted-foreground transition-colors hover:text-foreground',
        className
      )}
    >
      <RotateCw aria-hidden className="size-3" />
    </button>
  )
}
