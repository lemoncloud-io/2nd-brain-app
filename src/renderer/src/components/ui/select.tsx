import { ChevronDown } from 'lucide-react'
import { cn } from '@renderer/lib/utils'

/**
 * 고르기 칸 — 네이티브 select(키보드·화면 읽기가 그대로)에 Input 과 같은 테두리·높이를 주고 펼침 표시를 붙인다.
 * 설정 대화상자의 행 오른쪽 컨트롤이다. className 은 감싼 상자에 붙는다(폭 등)
 */
export const Select = ({
  className,
  children,
  ...props
}: React.ComponentProps<'select'>): React.JSX.Element => (
  <div className={cn('relative min-w-0', className)}>
    <select
      data-slot="select"
      className="focus-ring tactile h-9 w-full min-w-0 appearance-none rounded-md border border-input-border bg-background pr-8 pl-3 text-callout text-foreground focus-visible:border-focus-border disabled:cursor-not-allowed disabled:opacity-50"
      {...props}
    >
      {children}
    </select>
    <ChevronDown
      aria-hidden
      className="pointer-events-none absolute top-1/2 right-2.5 size-4 -translate-y-1/2 text-muted-foreground"
    />
  </div>
)
