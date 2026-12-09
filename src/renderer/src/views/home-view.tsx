// 홈 — 최근 보관함 카드와 새 보관함 단추 하나.
// 새 IPC 는 없다 — 최근 목록은 getVaultStatus 의 recentVaults, 바꾸기는 설정의 "보관함 바꾸기"와 같은 openVaultRecent,
// 새 보관함은 시작하기·설정이 쓰는 createVault 다. 마지막으로 연 시각은 IPC 에 없어 보이지 않는다.
// 홈은 탭 하나다(store openHome) — 문서 탭을 누르거나 지금 열린 카드를 누르면 보관함으로 돌아온다
import { useCallback, useEffect, useState } from 'react'
import { FolderPlus } from 'lucide-react'
import type { VaultStatus } from '../../../shared/ipc-contract'
import { useViewVisible } from '../components/layout/view-id'
import { Button } from '../components/ui/button'
import { useSetup } from '../hooks/use-setup'
import { cn } from '../lib/utils'
import { errorLine } from '../lib/user-error'
import { getT, useT } from '../lib/i18n'
import { useWorkbench } from '../store/workbench'
import { dirName } from '../lib/vault-path'

const VaultCard = ({
  dir,
  current,
  state,
  busy,
  onPick
}: {
  dir: string
  current: boolean
  /** 지금 열린 보관함의 상태 줄 — 다른 보관함은 위치를 보인다 */
  state: string | null
  busy: boolean
  onPick: () => void
}): React.JSX.Element => {
  const t = useT()
  const name = dirName(dir)
  return (
    <li>
      <button
        type="button"
        data-testid="home-vault-card"
        data-current={current || undefined}
        title={dir}
        disabled={busy}
        onClick={onPick}
        className={cn(
          'focus-ring tactile group flex w-full flex-col overflow-hidden rounded-xl border bg-background text-left disabled:opacity-60',
          current ? 'border-border' : 'border-hairline hover:border-border'
        )}
      >
        {/* 그림은 없다 — 이름 머리글자 면 */}
        <span
          aria-hidden
          className="flex h-20 w-full items-center justify-center bg-accent text-display text-muted-foreground"
        >
          {name.slice(0, 1).toUpperCase()}
        </span>
        <span className="flex min-w-0 flex-col gap-0.5 px-3 py-2.5">
          <span className="truncate text-callout font-medium">{name}</span>
          <span className="truncate text-caption text-muted-foreground">
            {current ? (
              <>
                <span data-testid="home-vault-open-badge">{t.home.openNow}</span>
                {state !== null && ` · ${state}`}
              </>
            ) : (
              dir
            )}
          </span>
        </span>
      </button>
    </li>
  )
}

export const HomeView = (): React.JSX.Element => {
  const t = useT()
  const visible = useViewVisible()
  const setup = useSetup()
  const leaveEditor = useWorkbench((s) => s.leaveEditor)
  const leaveHome = useWorkbench((s) => s.leaveHome)
  const [vault, setVault] = useState<VaultStatus | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const refresh = useCallback((): void => {
    window.api
      .getVaultStatus()
      .then(setVault)
      .catch((e: unknown) => setError(errorLine(e, getT().vaultSettings.statusFailed)))
  }, [])

  // 홈은 숨긴 채로도 마운트돼 있다 — 볼 때마다 다시 읽는다(다른 곳에서 보관함을 바꿨을 수 있다)
  useEffect(() => {
    if (visible) refresh()
  }, [visible, refresh])

  // 보관함을 바꾸는 일의 공통 틀 — 쓰던 글을 먼저 묻고, 진행 중 표시, 결과(오류 포함) 반영
  const run = (action: () => Promise<VaultStatus>, thenLeave = false): void =>
    leaveEditor(() => {
      setBusy(true)
      setError(null)
      action()
        .then((status) => {
          setVault(status)
          if (status.error) setError(status.error)
          // 다른 보관함으로 바꿨으면 홈에 머물지 않고 그 보관함의 문서 자리로 간다
          else if (thenLeave) leaveHome()
        })
        .catch((e: unknown) => setError(errorLine(e, getT().vaultSettings.statusFailed)))
        .finally(() => setBusy(false))
    })

  const recents = vault?.recentVaults ?? []
  const state = !setup.remoteKnown
    ? null
    : setup.remote === null
      ? t.home.localOnly
      : t.home.withTeam

  return (
    <div
      data-testid="home-view"
      className="scrollbar-thin min-h-0 min-w-0 flex-1 overflow-y-auto px-4 py-6 @xl:px-8 @xl:py-8"
    >
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h1 data-testid="view-title" className="text-title">
          {t.home.recents}
        </h1>
        <Button
          data-testid="home-new-vault"
          disabled={busy}
          onClick={() => run(() => window.api.createVault())}
        >
          <FolderPlus aria-hidden /> {t.home.newVault}
        </Button>
      </div>
      {error !== null && (
        <p role="alert" data-testid="home-error" className="mt-3 text-callout text-destructive">
          {error}
        </p>
      )}
      {recents.length === 0 ? (
        <p data-testid="home-empty" className="mt-4 text-callout text-muted-foreground">
          {vault === null ? t.shell.loading : t.home.recentsEmpty}
        </p>
      ) : (
        <ul className="mt-4 grid grid-cols-[repeat(auto-fill,minmax(min(100%,11rem),1fr))] gap-4">
          {recents.map((dir) => {
            const current = dir === vault?.vaultDir
            return (
              <VaultCard
                key={dir}
                dir={dir}
                current={current}
                state={current ? state : null}
                busy={busy}
                onPick={
                  current ? leaveHome : () => run(() => window.api.openVaultRecent(dir), true)
                }
              />
            )
          })}
        </ul>
      )}
    </div>
  )
}
