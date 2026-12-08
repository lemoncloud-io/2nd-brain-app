// 레일 맨 위 Doki 로고 단추 — 누르면 메뉴(설정 ⌘, · 업데이트 · 파일 · 보기, 몸통은 logo-menu-body.tsx).
// 받아 둔 새 버전이 있으면 로고에 점이 서고 메뉴에 "다시 시작해 새 버전" 항목이 선다 — 예전 사이드바 패널의 다시 시작 줄 자리다
// (그 줄은 지웠다). 단추와 점만 첫 화면 몫이고, 메뉴 몸통은 처음 쓸 때 받는다.
import { useState } from 'react'
import { lazyPart, type PartFailure } from '../lazy-part'
import { RetryPartButton } from '../retry-part-button'
import { BrandMark } from '../brand-mark'
import { useUpdate, type UseUpdate } from '../../hooks/use-update'
import { useT } from '../../lib/i18n'

type BodyProps = { children: React.ReactElement; wantOpen: boolean; update: UseUpdate }

const LogoMenuBody = lazyPart<BodyProps>(
  () => import('./logo-menu-body').then((m) => m.LogoMenuBody),
  // 받는 동안은 같은 단추를 그대로 — 누르면 받자마자 열리게 알려 둔다(아래 LogoMenu 가 children 을 쥔다)
  ({ children }: BodyProps) => children,
  // 못 받으면 말없이 죽은 단추로 두지 않는다 — 다시 불러오기
  ({ onRetry }: PartFailure) => <RetryPartButton onRetry={onRetry} className="size-8" />
)

export const LogoMenu = (): React.JSX.Element => {
  const t = useT()
  const update = useUpdate()
  const [wantOpen, setWantOpen] = useState(false)
  const ready = update.state?.kind === 'ready' ? update.state.version : null
  const button = (
    <button
      type="button"
      data-testid="logo-menu"
      aria-label={t.shell.logoMenu.open}
      title={t.shell.logoMenu.open}
      aria-describedby={ready !== null ? 'logo-menu-dot-note' : undefined}
      // 받는 동안 눌렀으면 받자마자 연다 — 받은 뒤에는 메뉴 자신의 누름이 연다
      onClick={() => setWantOpen(true)}
      className="focus-ring tactile relative flex size-8 items-center justify-center rounded-md hover:bg-accent"
    >
      <BrandMark size={20} />
      {ready !== null && (
        <>
          <span
            data-testid="logo-menu-dot"
            aria-hidden
            className="absolute top-0.5 right-0.5 size-2 rounded-full bg-primary"
          />
          <span id="logo-menu-dot-note" className="sr-only">
            {t.shell.logoMenu.dot(ready)}
          </span>
        </>
      )}
    </button>
  )
  return (
    <LogoMenuBody wantOpen={wantOpen} update={update}>
      {button}
    </LogoMenuBody>
  )
}
