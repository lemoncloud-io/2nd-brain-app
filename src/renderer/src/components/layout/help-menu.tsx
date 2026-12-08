// 레일 맨 아래 "?" 단추 — 누르면 도움말 메뉴(사용 안내 · 시작하기 · 문제 알리기 · 단축키 · 소개 투어 · 설정, 몸통은 help-menu-body.tsx).
// 단추만 첫 화면 몫이고 메뉴 몸통은 처음 쓸 때 받는다. 레일의 사용 안내·설정 칸은 그대로 둔다(AC-1 — 이 메뉴는 같은 곳으로 가는 또 하나의 입구).
import { useState } from 'react'
import { CircleHelp } from 'lucide-react'
import { lazyPart, type PartFailure } from '../lazy-part'
import { RetryPartButton } from '../retry-part-button'
import { useT } from '../../lib/i18n'

type BodyProps = { children: React.ReactElement; wantOpen: boolean }

const HelpMenuBody = lazyPart<BodyProps>(
  () => import('./help-menu-body').then((m) => m.HelpMenuBody),
  ({ children }: BodyProps) => children,
  ({ onRetry }: PartFailure) => <RetryPartButton onRetry={onRetry} className="size-8" />
)

export const HelpMenu = (): React.JSX.Element => {
  const t = useT()
  const [wantOpen, setWantOpen] = useState(false)
  return (
    <HelpMenuBody wantOpen={wantOpen}>
      <button
        type="button"
        data-testid="help-menu"
        aria-label={t.shell.helpMenu.open}
        title={t.shell.helpMenu.open}
        onClick={() => setWantOpen(true)}
        className="focus-ring tactile flex size-8 shrink-0 items-center justify-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground"
      >
        <CircleHelp aria-hidden className="size-4" />
      </button>
    </HelpMenuBody>
  )
}
