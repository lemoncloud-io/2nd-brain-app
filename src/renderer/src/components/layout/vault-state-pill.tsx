// 창 머리줄 오른쪽 끝 보관함 상태 알약(Onlook "Local Only" 자리) — 내 PC 에만 · 팀과 맞음 · 받을 것 N·보낼 것 N.
// 사이드바 SyncLine·ShareLine 과 같은 상태를 읽는다(useSetup 의 remote·sync) — 새 IPC 는 없다.
// 올리면 툴팁에 팀 저장소 이름과 보낼 것·받을 것 수, 확인한 시각. 누르면 설정의 팀 저장소(GitHub) 묶음으로 간다.
import { useSetup } from '../../hooks/use-setup'
import { GITHUB_SECTION, revealSettingsSection } from '../../lib/reveal-settings'
import { getLocale, useT } from '../../lib/i18n'
import { useWorkbench } from '../../store/workbench'

/** 저장소 주소에서 `소유자/이름` 만 — 주소 꼴을 모르면 그대로 */
const repoLabel = (url: string): string => {
  const match = /([^/:]+\/[^/]+?)(?:\.git)?\/?$/.exec(url)
  return match?.[1] ?? url
}

export const VaultStatePill = (): React.JSX.Element => {
  const t = useT()
  const { remote, remoteKnown, sync } = useSetup()
  const setView = useWorkbench((s) => s.setView)
  // 팀 저장소가 없다고 확인했거나 받으러 나가 보니 없었다 — SyncLine 의 solo·no-remote 와 같은 판단
  const solo =
    (remoteKnown && remote === null && sync.held === null) || sync.skipped === 'no-remote'
  const pill = t.shell.vaultPill
  const parts = [
    ...(sync.behind > 0 ? [pill.receive(sync.behind)] : []),
    ...(sync.ahead > 0 ? [pill.send(sync.ahead)] : [])
  ]
  const text = solo
    ? pill.solo
    : !remoteKnown
      ? t.shell.checking
      : parts.length > 0
        ? parts.join(' · ')
        : pill.synced
  const at = sync.at === null ? null : new Date(sync.at).toLocaleTimeString(getLocale())
  const hint = solo
    ? pill.soloHint
    : pill.hint(remote === null ? '—' : repoLabel(remote.url), sync.ahead, sync.behind, at)
  const state = solo ? 'solo' : parts.length > 0 ? 'pending' : 'synced'
  return (
    <button
      type="button"
      data-testid="vault-state-pill"
      data-state={state}
      title={hint}
      aria-label={`${text} — ${hint}`}
      onClick={() => {
        setView('settings')
        revealSettingsSection(GITHUB_SECTION)
      }}
      className="focus-ring tactile h-7 max-w-48 shrink-0 truncate rounded-md border border-hairline px-2.5 text-caption text-muted-foreground hover:bg-accent hover:text-foreground"
    >
      {text}
    </button>
  )
}
