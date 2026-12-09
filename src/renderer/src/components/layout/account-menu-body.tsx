// 계정 메뉴 몸통 — 이름 · (로그인 전이면) GitHub 로그인 · 설정 · 도움말 · 로그아웃.
// 로그아웃은 되돌리기 어려워 확인 대화상자를 거친다 — 확인 없이 바로 끊지 않는다. 눌러야 뜨는 것이라 lazyPart 로 받는다(account-menu.tsx)
import { useState } from 'react'
import { DropdownMenu } from 'radix-ui'
import { ErrorNote } from '../error-note'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogTitle
} from '../ui/alert-dialog'
import { useSetup } from '../../hooks/use-setup'
import { GITHUB_SECTION, revealSettingsSection } from '../../lib/reveal-settings'
import { getT, useT } from '../../lib/i18n'
import { toUserError, type UserError } from '../../lib/user-error'
import { useWorkbench } from '../../store/workbench'
import { COLLISION_PADDING, ITEM, LABEL, MENU, SEPARATOR } from './menu-parts'

export const AccountMenuBody = ({
  children,
  wantOpen
}: {
  /** 눌리는 계정 행 — 메뉴가 이 행에 붙는다 */
  children: React.ReactElement
  /** 받는 동안 눌렀다 — 받자마자 연다 */
  wantOpen: boolean
}): React.JSX.Element => {
  const t = useT()
  const { github, refreshGithub } = useSetup()
  const openSettings = useWorkbench((s) => s.openSettings)
  const setView = useWorkbench((s) => s.setView)
  const [open, setOpen] = useState(wantOpen)
  const [confirming, setConfirming] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<UserError | null>(null)
  const loggedIn = github?.loggedIn === true
  const login = loggedIn ? (github?.login ?? null) : null

  const signOut = (): void => {
    setBusy(true)
    setError(null)
    window.api
      .githubSignOut()
      .then(() => {
        refreshGithub()
        setConfirming(false)
      })
      .catch((e: unknown) => setError(toUserError(e, getT().vaultSetup.githubLogoutFailed)))
      .finally(() => setBusy(false))
  }

  return (
    <>
      <DropdownMenu.Root open={open} onOpenChange={setOpen}>
        <DropdownMenu.Trigger asChild>{children}</DropdownMenu.Trigger>
        <DropdownMenu.Portal>
          <DropdownMenu.Content
            align="start"
            side="top"
            sideOffset={8}
            collisionPadding={COLLISION_PADDING}
            className={MENU}
          >
            {login !== null && (
              <>
                <DropdownMenu.Label data-testid="account-menu-name" className={LABEL}>
                  {login}
                </DropdownMenu.Label>
                <DropdownMenu.Separator className={SEPARATOR} />
              </>
            )}
            {github?.loggedIn === false && (
              <DropdownMenu.Item
                data-testid="account-menu-login"
                className={ITEM}
                onSelect={() => revealSettingsSection(GITHUB_SECTION)}
              >
                {t.vaultSetup.githubLogin}
              </DropdownMenu.Item>
            )}
            <DropdownMenu.Item
              data-testid="account-menu-settings"
              className={ITEM}
              onSelect={() => openSettings()}
            >
              {t.views.settings}
            </DropdownMenu.Item>
            <DropdownMenu.Item
              data-testid="account-menu-help"
              className={ITEM}
              onSelect={() => setView('guide')}
            >
              {t.shell.helpMenu.open}
            </DropdownMenu.Item>
            {loggedIn && (
              <>
                <DropdownMenu.Separator className={SEPARATOR} />
                <DropdownMenu.Item
                  data-testid="account-menu-signout"
                  className={ITEM}
                  onSelect={() => {
                    // 지난번 실패 문장을 들고 열지 않는다
                    setError(null)
                    setConfirming(true)
                  }}
                >
                  {t.vaultSetup.logout}
                </DropdownMenu.Item>
              </>
            )}
          </DropdownMenu.Content>
        </DropdownMenu.Portal>
      </DropdownMenu.Root>
      <AlertDialog open={confirming} onOpenChange={setConfirming}>
        <AlertDialogContent data-testid="account-signout-confirm">
          <AlertDialogTitle>{t.home.signOutTitle}</AlertDialogTitle>
          <AlertDialogDescription>{t.home.signOutBody}</AlertDialogDescription>
          {error !== null && <ErrorNote error={error} testId="account-signout-failed" />}
          <AlertDialogFooter>
            <AlertDialogCancel data-testid="account-signout-cancel">
              {t.vaultSetup.cancel}
            </AlertDialogCancel>
            <AlertDialogAction
              data-testid="account-signout-confirm-action"
              disabled={busy}
              onClick={(e) => {
                // 끝난 뒤에 닫는다 — 실패하면 열어 둔 채 사유를 보인다
                e.preventDefault()
                signOut()
              }}
            >
              {t.vaultSetup.logout}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  )
}
