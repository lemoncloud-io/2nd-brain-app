// 탭 띠 — 문서를 여러 장 띄워 놓고 오간다. 창 맨 위 줄(window-bar) 안에 선다(Onlook 레퍼런스):
// 테두리 없는 면 탭, 폭 200 고정, 고른 탭만 밝은 면. 뒤의 빈 곳은 창 끌기 칸이다.
import { useEffect, useRef } from 'react'
import { Globe, Plus, X } from 'lucide-react'
import { cn } from '../../lib/utils'
import { useWorkbench } from '../../store/workbench'
import { tabLabel, tabLabels, type Tab } from '../../store/tabs'
import { useT } from '../../lib/i18n'

/** 탭에 마우스를 올렸을 때 보이는 원문 — 파일이면 보관함 안의 자리 */
// 탭이 가리키는 패널 — 시작하기·지식 관리·설정에는 문서 패널이 없다(없는 id 를 가리키지 않게)
const PANEL_ID: Partial<Record<Tab['view'], string>> = { web: 'web-panel', doc: 'doc-panel' }

const tabTitle = (tab: Tab): string => {
  if (tab.view === 'web') return tab.web?.url ?? tabLabel(tab)
  const rel = tab.docMode === 'source' ? tab.source : tab.page
  return rel ?? tabLabel(tab)
}

export const DocTabs = (): React.JSX.Element => {
  const t = useT()
  const tabs = useWorkbench((s) => s.tabs)
  const tabAt = useWorkbench((s) => s.tabAt)
  const openTab = useWorkbench((s) => s.openTab)
  const closeTab = useWorkbench((s) => s.closeTab)
  const newTab = useWorkbench((s) => s.newTab)
  // 켜진 탭의 자리는 탭 칸이 아니라 live 필드가 정본이다(store § tabs) — 띠도 그쪽을 읽는다
  const view = useWorkbench((s) => s.view)
  const page = useWorkbench((s) => s.selectedPage)
  const source = useWorkbench((s) => s.selectedSource)
  const docMode = useWorkbench((s) => s.docMode)
  const web = useWorkbench((s) => s.web)

  const shown: Tab[] = tabs.map((tab, at) =>
    at === tabAt ? { ...tab, view, page, source, docMode, web } : tab
  )
  const labels = tabLabels(shown)
  // 막대 없는 띠라 넘치면 고른 탭이 화면 밖에 숨는다 — 고를 때마다 그 탭을 띠 안으로 민다
  const strip = useRef<HTMLDivElement>(null)
  useEffect(() => {
    strip.current
      ?.querySelector('[data-testid="doc-tab"][aria-selected="true"]')
      // jsdom 에는 scrollIntoView 가 없다
      ?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' })
  }, [tabAt, tabs.length])
  // 한 장뿐이면 닫기 대신 비운다 — 닫기 단추도 그때는 숨긴다
  const closable = tabs.length > 1
  // 닫은 뒤 초점을 살아남은 탭으로 — 버려진 단추에 두면 body 로 떨어진다.
  // 닫기는 동기라 다시 그리기는 이 틱 뒤에 온다 — 프레임 뒤에 찾는다
  const closeAndFocus = (id: string): void => {
    closeTab(id)
    requestAnimationFrame(() => {
      const alive = document.querySelector('[data-testid="doc-tab"][aria-selected="true"]')
      if (alive instanceof HTMLElement) alive.focus()
    })
  }

  return (
    <div className="flex h-full min-w-0 items-center gap-1">
      <div
        ref={strip}
        role="tablist"
        aria-label={t.shell.openTabs}
        data-testid="doc-tabs"
        className="scrollbar-none flex h-full min-w-0 items-stretch overflow-x-auto"
        onKeyDown={(e) => {
          // 탭 줄 규약 — 양옆·처음·마지막. 닫기는 Delete 로(닫은 뒤 이웃 탭이 초점을 받는다)
          if (e.key === 'Home' || e.key === 'End') {
            e.preventDefault()
            const next = shown[e.key === 'Home' ? 0 : shown.length - 1]
            openTab(next.id)
            document.getElementById(`doc-tab-${next.id}`)?.focus()
            return
          }
          if (e.key === 'Delete') {
            const id = (document.activeElement?.id ?? '').replace(/^doc-tab-/, '')
            const target = shown.find((tab) => tab.id === id)
            if (target && closable) {
              e.preventDefault()
              closeAndFocus(target.id)
            }
            return
          }
          const step = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0
          if (step === 0) return
          e.preventDefault()
          const next = shown[(tabAt + step + shown.length) % shown.length]
          openTab(next.id)
          document.getElementById(`doc-tab-${next.id}`)?.focus()
        }}
      >
        {shown.map((tab, at) => (
          // 탭과 닫기 단추는 형제다 — 탭 안에 단추를 두면 axe nested-interactive(탭 안의 상호작용 요소)에 걸린다.
          // 이 묶음 상자는 role=presentation 이라 tablist 의 자식은 탭들로 읽힌다
          <div
            key={tab.id}
            role="presentation"
            className={cn(
              'flex w-50 min-w-28 shrink items-center gap-1.5 text-callout font-medium',
              closable && 'pr-3',
              at === tabAt
                ? 'bg-accent text-foreground'
                : 'text-muted-foreground hover:bg-accent/50 hover:text-foreground'
            )}
          >
            <div
              role="tab"
              id={`doc-tab-${tab.id}`}
              data-testid="doc-tab"
              aria-selected={at === tabAt}
              // 패널은 고른 탭 하나만 그려진다
              aria-controls={at === tabAt ? PANEL_ID[tab.view] : undefined}
              aria-label={tabTitle(tab)}
              // 닫기 단추는 보조기기에서 숨기므로 닫는 키를 알린다
              aria-keyshortcuts={closable ? 'Delete' : undefined}
              tabIndex={at === tabAt ? 0 : -1}
              onClick={() => openTab(tab.id)}
              onKeyDown={(e) => {
                // 단추가 아니라 칸이라 Enter·Space는 여기서 눌러 준다
                // ←→·Delete·Home·End는 tablist가 맡는다
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault()
                  openTab(tab.id)
                }
              }}
              // 가운데 단추로 닫기 — 브라우저·Obsidian 에서 손이 기억하는 동작이다
              onAuxClick={(e) => {
                if (e.button !== 1) return
                e.preventDefault()
                closeAndFocus(tab.id)
              }}
              className={cn(
                // 탭은 줄 높이를 꽉 채워 바깥 링이 띠의 overflow 에 잘린다 — 초점은 탭 안쪽에 그린다
                'flex min-w-0 flex-1 cursor-pointer items-center gap-1.5 self-stretch pl-3 outline-none',
                'focus-visible:ring-2 focus-visible:ring-primary-ink focus-visible:ring-inset',
                !closable && 'pr-3'
              )}
            >
              {tab.view === 'web' && <Globe className="size-3.5 shrink-0" aria-hidden />}
              <span className="min-w-0 flex-1 truncate">{labels[at]}</span>
            </div>
            {/* 닫기 — 키보드는 탭에서 Delete, 마우스는 이 단추나 가운데 클릭이다. 보조기기에서는 숨긴다
              (tablist 가 품는 것은 tab 뿐이어야 한다 — axe aria-required-children), 그래서 Tab 순서에도 없다 */}
            {closable && (
              <button
                type="button"
                tabIndex={-1}
                aria-hidden
                aria-label={t.shell.closeTab(labels[at])}
                data-testid="doc-tab-close"
                onClick={() => closeAndFocus(tab.id)}
                className="focus-ring tactile -my-1 flex size-8 shrink-0 items-center justify-center rounded-sm text-muted-foreground opacity-60 hover:bg-background hover:text-foreground hover:opacity-100"
              >
                <X className="size-3.5" aria-hidden />
              </button>
            )}
          </div>
        ))}
      </div>
      <button
        type="button"
        aria-label={t.shell.newTab}
        aria-keyshortcuts="alt+meta+t"
        data-testid="doc-tab-new"
        onClick={newTab}
        className="focus-ring tactile shrink-0 rounded-md p-1 text-muted-foreground hover:bg-accent hover:text-foreground"
      >
        <Plus className="size-4" aria-hidden />
      </button>
    </div>
  )
}
