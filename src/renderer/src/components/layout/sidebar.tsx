// 왼쪽 사이드바 = 레일 + 패널 2단(Onlook 레퍼런스, 2026-12-08).
// 레일: 로고 · 파일 · 태그 · (시작하기) · 지식 관리 · 사용 안내 · 설정 — 칸마다 아이콘 아래 글자가 붙는다
// (예전 "아이콘 레일이 아니라 글자다" 결정은 글자를 늘 보이는 레일로 바꿨다 — DESIGN.md § 셸).
// 패널: 보관함 이름(바꾸기) · 동기화·공유 줄 · 레일이 고른 칸(파일 트리·태그) · 아래 사용 안내 알약.
import { useCallback, useEffect, useState } from 'react'
import {
  Boxes,
  ChevronDown,
  CircleHelp,
  Files,
  Hash,
  Lightbulb,
  ListChecks,
  Settings
} from 'lucide-react'
import type { AppInfo, VaultStatus } from '../../../../shared/ipc-contract'
import { cn } from '../../lib/utils'
import { BrandMark } from '../brand-mark'
import { useWorkbench, type SidebarPane } from '../../store/workbench'
import { VAULT_SECTION, revealSettingsSection } from '../../lib/reveal-settings'
import { useSetup } from '../../hooks/use-setup'
import { setupComplete } from '../../lib/start-steps'
import { knowledgeBadge, knowledgeBadgeLabel, useKnowledgeCounts } from '../../lib/knowledge-badge'
import { SidebarPanes } from './sidebar-panes'
import { RailButton, SidebarRail } from './sidebar-rail'
import { RAIL_WIDTH } from './shell-fit'
import { PanelResizeHandle } from './panel-resize-handle'
import { StatusDot } from './settings-section'
import { SyncLine } from './sync-line'
import { ShareLine } from './share-line'
import { UpdateRestart } from './update-restart'
import type { PanelWidth } from './use-panel-width'
import { getT } from '../../lib/i18n'
import { useT } from '../../lib/i18n'
import { ENGINE_NAME } from '../../lib/install-guide'

const vaultName = (dir: string | null): string =>
  dir === null ? getT().shell.vaultNotChosen : (dir.split(/[\\/]/).filter(Boolean).pop() ?? dir)

export const Sidebar = ({
  panel,
  shown,
  onShowPanel
}: {
  panel: PanelWidth
  /** 패널이 펴져 있는가 — 접혀도 레일은 남고 패널은 언마운트하지 않는다(편 폴더·스크롤·센 수가 다시 시작되면 안 된다) */
  shown: boolean
  /** 접힌 패널을 편다 — 파일·태그 칸을 누를 때. 창이 좁아 못 펴면 주지 않는다 */
  onShowPanel?: () => void
}): React.JSX.Element => {
  const t = useT()
  const view = useWorkbench((s) => s.view)
  const setView = useWorkbench((s) => s.setView)
  const pane = useWorkbench((s) => s.sidebarPane)
  const setPane = useWorkbench((s) => s.setSidebarPane)
  const vaultDir = useWorkbench((s) => s.vaultDir)
  const setup = useSetup()
  const [info, setInfo] = useState<AppInfo | null>(null)
  const [vault, setVault] = useState<VaultStatus | null>(null)
  const counts = useKnowledgeCounts()

  const refresh = useCallback((): void => {
    // 보관함 줄 문구만 채운다 — 못 읽으면 "확인 중…" 으로 남고, 실제 안내와 다시 확인은 SetupGate 가 맡는다
    window.api.getVaultStatus().then(setVault).catch(console.error)
  }, [])

  useEffect(() => {
    window.api.getAppInfo().then(setInfo).catch(console.error)
  }, [])

  // 설정에서 로그인·보관함을 바꾸고 나오면 다시 확인한다
  useEffect(() => {
    if (view !== 'settings') refresh()
  }, [view, refresh])

  // 보관함이 바뀌면 상태 점 문구를 다시 읽는다 — 배지 수는 useKnowledgeCounts 가 센다
  useEffect(
    () =>
      window.api.onWikiChanged((rels) => {
        if (rels.length === 0) refresh()
      }),
    [refresh]
  )

  // 연결 줄은 시작하기·설정과 같은 준비 상태를 읽는다 — 따로 읽어 두면 시작하기에서 연결해도
  // 보관함을 만들 때까지 "설치 안 됨" 으로 남았다(2026-12-07 처음 쓰는 사람)
  const engine = setup.engineStatus ?? null
  const engineName = ENGINE_NAME[engine?.engine ?? 'claude']
  const engineOk = engine !== null && !('missing' in engine.cli) && engine.auth.loggedIn
  const engineText =
    engine === null
      ? t.shell.checking
      : 'missing' in engine.cli
        ? t.shell.engineMissing
        : engine.auth.loggedIn
          ? t.shell.engineConnected(engine.auth.email ?? null)
          : engine.auth.unknown
            ? t.shell.engineUnknown
            : t.shell.engineLoggedOut
  // 이름 아래 줄은 확인 중이거나 보관함이 망가졌을 때만 뜬다
  const vaultText =
    vault === null || vault.vaultDir === null
      ? t.shell.checking
      : t.shell.vaultBroken(vault.vaultDir)
  const hasVault = setup.vault === 'ok'
  const badge = knowledgeBadge(counts)
  // 첫 페이지가 위키에 들어갈 때까지 시작하기를 둔다. 끝난 뒤에도 설정에서 다시 열 수 있으므로,
  // 그렇게 열려 있는 동안에는 보이는 자리에 표시가 있어야 한다
  const showStart = !setupComplete(setup) || view === 'start'

  // 파일·태그 칸은 문서 자리와 짝이다 — 다른 화면(지식 관리·사용 안내…)에서 누르면 문서 자리로 돌아온다
  // (옛 "문서로 돌아가기" 단추의 자리)
  const onDoc = view === 'doc' || view === 'web'
  const openPane = (id: SidebarPane): void => {
    setPane(id)
    if (!onDoc) setView('doc')
    if (!shown) onShowPanel?.()
  }

  return (
    <aside
      data-testid="sidebar"
      // 패널을 접어도 레일은 남는다(Onlook 레퍼런스) — 좁은 창·화면 확대에서도 설정·지식 관리로 가는 입구가 화면에 있다
      style={{ width: shown ? panel.width : RAIL_WIDTH }}
      // 접히면 레일의 오른쪽 선이 경계다 — 선이 둘 겹쳐 60 을 넘지 않게
      className={cn(
        'relative flex shrink-0 flex-row bg-sidebar',
        shown && 'border-r border-hairline'
      )}
    >
      <SidebarRail label={t.shell.sidebarViews} top={<BrandMark size={20} />}>
        <RailButton
          id="files"
          label={t.files.panes.files}
          icon={Files}
          active={onDoc && pane === 'files'}
          onClick={() => openPane('files')}
        />
        <RailButton
          id="tags"
          label={t.files.panes.tags}
          icon={Hash}
          active={onDoc && pane === 'tags'}
          onClick={() => openPane('tags')}
        />
        {showStart && (
          <RailButton
            id="start"
            label={t.views.start}
            icon={ListChecks}
            active={view === 'start'}
            onClick={() => setView('start')}
          />
        )}
        <RailButton
          id="knowledge"
          label={t.views.knowledge}
          title={t.shell.knowledgeHint}
          icon={Boxes}
          active={view === 'knowledge'}
          badge={badge}
          detail={knowledgeBadgeLabel(counts)}
          onClick={() => setView('knowledge')}
        />
        <RailButton
          id="guide"
          label={t.views.guide}
          icon={CircleHelp}
          active={view === 'guide'}
          onClick={() => setView('guide')}
        />
        <RailButton
          id="settings"
          label={t.views.settings}
          icon={Settings}
          active={view === 'settings'}
          onClick={() => setView('settings')}
        />
      </SidebarRail>

      <div
        data-testid="sidebar-panel"
        className={cn('min-w-0 flex-1 flex-col', shown ? 'flex' : 'hidden')}
      >
        {/* 패널 머리 — 보관함 이름. 이름은 정적 라벨이 아니라 바꾸는 단추라 펼침 표시를 단다 */}
        <div className="px-2.5 pt-3 pb-2" data-testid="sidebar-brand">
          <button
            type="button"
            // 이름은 보이는 글("<보관함> 바꾸기")로 둔다 — 다른 aria-label 이면 음성 조작이 안 먹는다(WCAG 2.5.3)
            title={t.shell.vaultSettings}
            // 설정 맨 위(AI 연결)가 아니라 보관함 묶음으로 — "바꾸기" 를 눌렀다(2026-12-02)
            onClick={() => {
              setView('settings')
              revealSettingsSection(VAULT_SECTION)
            }}
            aria-describedby={vault?.vaultDir ? 'sidebar-vault-path' : undefined}
            className="focus-ring tactile flex w-full items-center gap-1.5 rounded-md px-1.5 py-1 text-left hover:bg-accent"
          >
            <StatusDot
              className="mt-0"
              tone={vault?.vaultDir ? (vault.valid ? 'ok' : 'warn') : 'idle'}
            />
            <span
              title={vault?.vaultDir ?? undefined}
              className="min-w-0 flex-1 truncate text-heading text-foreground"
            >
              {vaultName(vaultDir ?? vault?.vaultDir ?? null)}
            </span>
            {/* 위치는 마우스를 올려야 보였다 — 키보드·화면 읽기도 들을 수 있게 단추 설명으로 단다 */}
            {vault?.vaultDir && (
              <span id="sidebar-vault-path" className="sr-only">
                {t.shell.vaultAt(vault.vaultDir)}
              </span>
            )}
            {/* 바꾸는 단추라는 것이 보여야 한다 — 이름만 있으면 정적 라벨로 읽힌다 */}
            <span className="shrink-0 text-caption text-muted-foreground">{t.shell.change}</span>
            <ChevronDown aria-hidden className="size-3.5 shrink-0 text-muted-foreground" />
          </button>
          {/* 보관함을 고르기 전에는 이름 자리가 이미 "보관함 고르기 전" 이다 — 같은 말을 두 줄로 두지 않는다.
              제대로 열린 보관함의 위치(전체 경로)는 이름에 대면 뜬다 — 늘 보이면 처음 쓰는 사람에게 뜻 없는 글이다 */}
          {vault?.vaultDir !== null && !vault?.valid && (
            <p
              data-testid="sidebar-vault"
              title={vaultText}
              className="truncate px-1.5 text-caption text-muted-foreground"
            >
              {vaultText}
            </p>
          )}
        </div>
        {/* 팀 변경 받기·내 수정 보내기는 보관함이 있어야 뜻이 있다 — 첫 실행에 "다시 확인" 이 떠 있었다(2026-12-01) */}
        {hasVault && <SyncLine />}
        {hasVault && <ShareLine />}
        <UpdateRestart />

        <div className="flex min-h-0 flex-1 flex-col border-t border-hairline pt-2">
          <SidebarPanes />
        </div>

        <div className="shrink-0 px-2.5 pt-1 pb-2.5">
          {/* Onlook Tips 알약 자리 — 사용 안내로 간다 */}
          <button
            type="button"
            data-testid="sidebar-guide-pill"
            onClick={() => setView('guide')}
            className="focus-ring tactile inline-flex h-7 items-center gap-1.5 rounded-lg bg-accent px-2.5 text-callout text-foreground hover:bg-accent/70"
          >
            <Lightbulb aria-hidden className="size-3.5" />
            {t.shell.tourPill}
          </button>
          <p data-testid="app-version" className="sr-only">
            {info ? t.shell.appVersion(info.version) : t.shell.loading}
          </p>
          {/* 보이는 줄 하나만 — 같은 말을 sr-only 로 한 번 더 두지 않는다 */}
          <p
            data-testid="sidebar-claude"
            className="mt-1.5 flex items-center gap-1.5 px-1 text-caption text-muted-foreground"
          >
            <StatusDot
              className="mt-0"
              tone={engine === null ? 'idle' : engineOk ? 'ok' : 'warn'}
            />
            <span className="truncate">
              {engineName} {engineText}
            </span>
          </p>
        </div>
      </div>

      {shown && <PanelResizeHandle label={t.shell.sidebarWidth} panel={panel} />}
    </aside>
  )
}
