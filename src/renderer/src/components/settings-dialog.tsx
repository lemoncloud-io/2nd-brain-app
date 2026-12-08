// 설정 대화상자 — 셸 위에 뜬다(Onlook 레퍼런스, 2026-12-08). 왼쪽 목록(settings-nav)이 절로 내려가고, 오른쪽은
// 절을 한 장에 이어 둔 몸통(views/settings-view.tsx)이다. 레일·로고 메뉴·도움말 메뉴·⌘,·깊은 링크(lib/reveal-settings.ts)가
// 모두 store 의 openSettings 하나로 열고, 닫아도 보던 화면(view)은 그대로다. 쓸 때 받는 조각이다(App lazyPart) —
// 못 받으면 열림 표시를 내려 둔다(components/reset-on-fail.tsx). Esc·닫기 단추로 닫히고 바깥 누르기로는 닫히지 않으며(저장 전 입력이
// 말없이 사라지지 않게) 초점은 대화상자 안에 갇힌다.
// 절 몸통은 한 번 열린 뒤 닫아도 언마운트하지 않는다 — 대화상자 프레임만 열 때마다 새로 서고, 몸통은 따로 둔 DOM 상자에
// 포털로 그려 프레임 안으로 옮겨 붙인다. 그래서 쓰던 입력·펼침이 다시 열어도 남는다
import { useCallback, useEffect, useState } from 'react'
import { createPortal } from 'react-dom'
import { Dialog } from 'radix-ui'
import { ListChecks, X } from 'lucide-react'
import { useT } from '../lib/i18n'
import { scrollToSettingsSection } from '../lib/reveal-settings'
import { cn } from '../lib/utils'
import { useWorkbench } from '../store/workbench'
import { SettingsBody } from '../views/settings-view'
import { useSettingsSections } from '../views/settings-sections'
import { Button } from './ui/button'
import { ViewContext } from './layout/view-id'

/** 절 몸통을 담는 상자 — 한 번 만들어 프레임 사이로 옮겨 붙인다(닫힌 동안은 문서 밖에 있다) */
const makeBodyHost = (): HTMLDivElement => {
  const host = document.createElement('div')
  host.className = 'mx-auto max-w-2xl'
  return host
}

/** 대화상자 틀 — 열려 있는 동안만 선다. 몸통은 호스트가 따로 들고 있다 */
const SettingsFrame = ({ bodyHost }: { bodyHost: HTMLDivElement }): React.JSX.Element => {
  const t = useT()
  const closeSettings = useWorkbench((s) => s.closeSettings)
  const reopenStart = useWorkbench((s) => s.reopenStart)
  const section = useWorkbench((s) => s.settingsSection)
  const clearSection = useWorkbench((s) => s.clearSettingsSection)
  const sections = useSettingsSections()
  const [current, setCurrent] = useState<string | null>(null)

  // 열면서(또는 열려 있는 채로) 넘어온 묶음으로 내려간다 — 한 번 내려가면 요청을 비운다
  // (목록의 현재 표시는 렌더 중에 맞춘다 — 효과에서 상태를 바꾸지 않는다)
  if (section !== null && current !== section) setCurrent(section)
  useEffect(() => {
    if (section === null) return
    scrollToSettingsSection(section)
    clearSection()
  }, [section, clearSection])

  const go = (id: string): void => {
    setCurrent(id)
    scrollToSettingsSection(id)
  }
  // 몸통 상자를 오른쪽 칸에 붙인다 — 프레임이 서는 순간 한 번
  const attach = useCallback(
    (pane: HTMLDivElement | null): void => {
      if (pane !== null) pane.appendChild(bodyHost)
    },
    [bodyHost]
  )

  return (
    <Dialog.Root open onOpenChange={(open) => !open && closeSettings()}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-[hsl(var(--shadow-color)/0.6)] animate-in fade-in-0 duration-150" />
        <Dialog.Content
          data-testid="settings-dialog"
          aria-describedby="settings-dialog-description"
          // 바깥 누르기로는 닫지 않는다 — 폼에 쓰던 글이 말없이 사라진다. Esc·닫기 단추·X 로만 닫힌다
          onInteractOutside={(e) => e.preventDefault()}
          className="fixed top-1/2 left-1/2 z-50 flex h-[min(46rem,calc(100dvh-2rem))] w-[min(60rem,calc(100vw-2rem))] -translate-x-1/2 -translate-y-1/2 flex-col overflow-hidden rounded-xl border border-border bg-elevated text-foreground shadow-overlay outline-none animate-in fade-in-0 zoom-in-95 duration-150 sm:flex-row"
        >
          {/* 왼쪽 목록 — 좁은 창에서는 위로 올라와 줄바꿈. 낮은 창에서는 목록이 스크롤한다 */}
          <nav
            aria-label={t.settings.toc}
            data-testid="settings-nav"
            className="flex shrink-0 flex-wrap items-center gap-1 border-b border-hairline bg-sidebar p-3 sm:w-52 sm:flex-col sm:flex-nowrap sm:items-stretch sm:overflow-y-auto sm:border-r sm:border-b-0 sm:pb-6"
          >
            <Dialog.Title className="hidden px-2 pt-1 pb-2 text-heading sm:block">
              {t.settings.title}
            </Dialog.Title>
            {sections.map(({ id, label }) => (
              <a
                key={id}
                href={`#${id}`}
                aria-current={current === id ? 'location' : undefined}
                onClick={(e) => {
                  e.preventDefault()
                  go(id)
                }}
                className={cn(
                  'focus-ring rounded-md px-2 py-1.5 text-callout hover:bg-accent',
                  current === id ? 'bg-accent text-foreground' : 'text-muted-foreground'
                )}
              >
                {label}
              </a>
            ))}
            {/* 머리를 한 줄로 두려고 목록 아래로 내렸다 */}
            <Button
              variant="ghost"
              size="sm"
              data-testid="reopen-start"
              className="justify-start sm:mt-auto"
              onClick={reopenStart}
            >
              <ListChecks aria-hidden /> {t.settings.reopenStart}
            </Button>
          </nav>
          <div className="flex min-h-0 min-w-0 flex-1 flex-col">
            {/* 머리는 한 줄 — 설명 문장은 좁거나 낮은 창에서 눈에서만 감춘다(읽는 도구에는 남는다) */}
            <header className="flex shrink-0 items-center gap-3 border-b border-hairline px-6 py-2">
              <h2 data-testid="view-title" className="shrink-0 text-title sm:sr-only">
                {t.settings.title}
              </h2>
              <Dialog.Description
                id="settings-dialog-description"
                data-testid="view-description"
                className="min-w-0 flex-1 text-caption text-muted-foreground max-lg:sr-only [@media(max-height:720px)]:sr-only"
              >
                {t.settings.description}
              </Dialog.Description>
              <Dialog.Close asChild>
                <Button
                  variant="ghost"
                  size="icon"
                  data-testid="settings-close"
                  aria-label={t.settings.close}
                  className="ml-auto"
                >
                  <X aria-hidden />
                </Button>
              </Dialog.Close>
            </header>
            <div ref={attach} className="scrollbar-thin min-h-0 flex-1 overflow-y-auto px-6 py-6" />
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  )
}

export const SettingsDialog = ({
  open
}: {
  open: boolean
  onFailed: () => void
}): React.JSX.Element => {
  // 몸통 상자는 호스트가 사는 동안 하나다
  const [bodyHost] = useState(makeBodyHost)
  return (
    <>
      {/* 몸통은 닫아도 그대로 마운트돼 있다 — 보이는 상태는 ViewContext 로 알린다(폴링이 숨은 동안 멈춘다) */}
      {createPortal(
        <ViewContext.Provider value="settings">
          <SettingsBody />
        </ViewContext.Provider>,
        bodyHost
      )}
      {open && <SettingsFrame bodyHost={bodyHost} />}
    </>
  )
}
