// 설정 대화상자 — 셸 위에 뜬다. 왼쪽 목록(settings-nav)이 절로 내려가고, 오른쪽은
// 절을 한 장에 이어 둔 몸통(views/settings-view.tsx)이다. 레일·로고 메뉴·도움말 메뉴·⌘,·깊은 링크(lib/reveal-settings.ts)가
// 모두 store 의 openSettings 하나로 열고, 닫아도 보던 화면(view)은 그대로다. 쓸 때 받는 조각이다(App lazyPart) —
// 못 받으면 열림 표시를 내려 둔다(components/reset-on-fail.tsx). Esc·닫기 단추로 닫히고 바깥 누르기로는 닫히지 않으며(저장 전 입력이
// 말없이 사라지지 않게) 초점은 대화상자 안에 갇힌다.
// 절 몸통은 한 번 열린 뒤 닫아도 언마운트하지 않는다 — 대화상자 프레임만 열 때마다 새로 서고, 몸통은 따로 둔 DOM 상자에
// 포털로 그려 프레임 안으로 옮겨 붙인다. 그래서 쓰던 입력·펼침이 다시 열어도 남는다
import { useCallback, useEffect, useRef, useState } from 'react'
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

/** 스크롤 칸 높이 중 이 비율 위로 머리가 올라온 마지막 절이 지금 보는 절이다 */
const SPY_LINE = 1 / 3

/**
 * 지금 보는 절 — 맨 위면 첫 절, 맨 아래까지 내렸으면 마지막 절(첫·끝 절은 짧아 기준선과 어긋난다),
 * 아니면 머리가 기준선을 넘은 마지막 절
 */
const sectionInView = (pane: HTMLElement, ids: string[]): string | null => {
  if (pane.scrollTop <= 2) return ids[0] ?? null
  if (pane.scrollTop + pane.clientHeight >= pane.scrollHeight - 2) return ids.at(-1) ?? null
  const line = pane.getBoundingClientRect().top + pane.clientHeight * SPY_LINE
  let found: string | null = null
  for (const id of ids) {
    const el = document.getElementById(id)
    if (el === null) continue
    if (el.getBoundingClientRect().top > line) break
    found = id
  }
  return found ?? ids[0] ?? null
}

/**
 * 본문 스크롤을 따라 목록의 현재 절을 바꾼다. 목록·깊은 링크로 옮긴 절은 그 스크롤이 남긴 자리에서 사람이 다시 움직일
 * 때까지 붙든다 — 맨 아래 짧은 절(업데이트·고급)은 머리까지 못 내려가 계산하면 옆 절이 잡힌다.
 * 반환값 pin() 은 그 절로 스크롤하기 직전에 부르고, 돌려받은 함수를 스크롤이 끝난 뒤 부른다(그 자리를 기억한다)
 */
const useScrollSpy = (
  pane: HTMLElement | null,
  ids: string[],
  setCurrent: (id: string) => void
): (() => () => void) => {
  // top: 옮겨 스크롤한 자리 — 아직 스크롤하기 전이면 null
  const pinned = useRef<{ top: number | null } | null>(null)
  const key = ids.join(' ')
  useEffect(() => {
    if (pane === null) return
    const list = key.split(' ')
    const update = (): void => {
      if (pinned.current !== null) return
      const id = sectionInView(pane, list)
      if (id !== null) setCurrent(id)
    }
    const onScroll = (): void => {
      const pin = pinned.current
      if (pin !== null) {
        if (pin.top === null || Math.abs(pane.scrollTop - pin.top) < 2) return
        pinned.current = null
      }
      update()
    }
    // 열 때 첫 표시 — 깊은 링크로 열었으면 pin 이 먼저 서 있어 건너뛴다
    const frame = requestAnimationFrame(update)
    pane.addEventListener('scroll', onScroll, { passive: true })
    return () => {
      cancelAnimationFrame(frame)
      pane.removeEventListener('scroll', onScroll)
    }
  }, [pane, key, setCurrent])
  return useCallback((): (() => void) => {
    const pin = { top: null as number | null }
    pinned.current = pin
    return () => {
      pin.top = pane?.scrollTop ?? 0
    }
  }, [pane])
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
  const [pane, setPane] = useState<HTMLDivElement | null>(null)
  const pin = useScrollSpy(
    pane,
    sections.map((s) => s.id),
    setCurrent
  )

  // 열면서(또는 열려 있는 채로) 넘어온 묶음으로 내려간다 — 한 번 내려가면 요청을 비운다
  // (목록의 현재 표시는 렌더 중에 맞춘다 — 효과에서 상태를 바꾸지 않는다)
  if (section !== null && current !== section) setCurrent(section)
  useEffect(() => {
    if (section === null) return
    scrollToSettingsSection(section, pin())
    clearSection()
  }, [section, clearSection, pin])

  const go = (id: string): void => {
    setCurrent(id)
    scrollToSettingsSection(id, pin())
  }
  // 몸통 상자를 오른쪽 칸에 붙인다 — 프레임이 서는 순간 한 번. 스크롤 칸은 목록 표시가 따라가도록 쥔다
  const attach = useCallback(
    (el: HTMLDivElement | null): void => {
      if (el !== null) el.appendChild(bodyHost)
      setPane(el)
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
            <div
              ref={attach}
              data-testid="settings-body"
              className="scrollbar-thin min-h-0 flex-1 overflow-y-auto px-6 py-6"
            />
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
