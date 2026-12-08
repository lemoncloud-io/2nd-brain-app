// 홈 화면 왼쪽 아래 계정 행 — GitHub 계정(없으면 로그인 안내)을 보이고 누르면 계정 메뉴(몸통은 account-menu-body.tsx).
// 행과 아바타만 이 파일이고 메뉴 몸통은 처음 쓸 때 받는다. 못 받으면 같은 자리에 다시 불러오기가 선다
import { useState } from 'react'
import { ChevronsUpDown } from 'lucide-react'
import { lazyPart, type PartFailure } from '../lazy-part'
import { RetryPartButton } from '../retry-part-button'
import { useSetup } from '../../hooks/use-setup'
import { useT } from '../../lib/i18n'

type BodyProps = { children: React.ReactElement; wantOpen: boolean }

const AccountMenuBody = lazyPart<BodyProps>(
  () => import('./account-menu-body').then((m) => m.AccountMenuBody),
  ({ children }: BodyProps) => children,
  ({ onRetry }: PartFailure) => <RetryPartButton onRetry={onRetry} className="size-8" />
)

export const AccountMenu = (): React.JSX.Element => {
  const t = useT()
  const { github } = useSetup()
  const [wantOpen, setWantOpen] = useState(false)
  const login = github?.loggedIn ? (github.login ?? null) : null
  return (
    <AccountMenuBody wantOpen={wantOpen}>
      <button
        type="button"
        data-testid="account-menu"
        aria-label={t.home.account}
        onClick={() => setWantOpen(true)}
        className="focus-ring tactile flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left hover:bg-accent"
      >
        <span
          aria-hidden
          className="flex size-7 shrink-0 items-center justify-center rounded-full bg-accent text-caption font-medium text-foreground"
        >
          {(login ?? 'G').slice(0, 1).toUpperCase()}
        </span>
        <span className="min-w-0 flex-1 truncate text-callout">
          {/* 로그인 상태를 읽는 동안은 자리 글 — 로그인 전이라고 잘못 말하지 않는다 */}
          {github === null ? t.shell.loading : (login ?? t.vaultSetup.githubLogin)}
        </span>
        <ChevronsUpDown aria-hidden className="size-3.5 shrink-0 text-muted-foreground" />
      </button>
    </AccountMenuBody>
  )
}
