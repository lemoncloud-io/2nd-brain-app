// 도움말 메뉴 몸통 — 사용 안내 · 둘러보기(소개 투어) · 단축키(표 대화상자) | 시작하기 · 문제 알리기(= 진단 정보 내보내기).
// 눌러야 뜨는 것이라 lazyPart 로 받는다(help-menu.tsx). 대화상자(단축키·문제 알리기 결과)는 이 묶음 안에서 필요할 때만 마운트된다.
// 새 동작은 없다 — 화면 이동은 setView, 진단은 useExportDiagnostics, 투어는 setTourOpen 을 그대로 부른다.
// 설정은 넣지 않는다 — 바로 위 레일 설정 칸·로고 메뉴·⌘, 가 있다(같은 입구를 다섯 곳에 두지 않는다, 2026-12-09).
import { useState } from 'react'
import { DropdownMenu, Dialog } from 'radix-ui'
import { ErrorNote } from '../error-note'
import { Button } from '../ui/button'
import { useExportDiagnostics } from '../../hooks/use-export-diagnostics'
import { COMMANDS } from '../../lib/commands'
import { useT } from '../../lib/i18n'
import { useWorkbench } from '../../store/workbench'
import { COLLISION_PADDING, ITEM, MENU, SEPARATOR } from './menu-parts'
import { shortcutRows } from './shortcut-rows'

const DIALOG_OVERLAY =
  'fixed inset-0 z-50 bg-[hsl(var(--shadow-color)/0.32)] data-[state=open]:animate-in data-[state=open]:fade-in-0 data-[state=closed]:animate-out data-[state=closed]:fade-out-0'
const DIALOG_CONTENT =
  'fixed top-1/2 left-1/2 z-50 grid w-[calc(100%-2rem)] max-w-sm -translate-x-1/2 -translate-y-1/2 gap-4 rounded-lg border border-border bg-elevated p-5 shadow-overlay duration-150 ease-tactile data-[state=open]:animate-in data-[state=open]:fade-in-0 data-[state=open]:zoom-in-95 data-[state=closed]:animate-out data-[state=closed]:fade-out-0'

/** 단축키 표 — 명령 표에서 키가 있는 것을 그대로 읽는다(여기에 따로 적지 않는다) */
const ShortcutsDialog = ({ onClose }: { onClose: () => void }): React.JSX.Element => {
  const t = useT().shell.helpMenu
  const rows = shortcutRows(COMMANDS)
  return (
    <Dialog.Root open onOpenChange={(open) => !open && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className={DIALOG_OVERLAY} />
        <Dialog.Content aria-describedby="help-shortcuts-detail" className={DIALOG_CONTENT}>
          <div
            data-testid="help-shortcuts"
            className="grid max-h-[80vh] grid-rows-[auto_auto_1fr_auto] gap-3"
          >
            <Dialog.Title className="text-heading text-foreground">{t.shortcutsTitle}</Dialog.Title>
            <Dialog.Description
              id="help-shortcuts-detail"
              className="text-callout text-muted-foreground"
            >
              {t.shortcutsDetail}
            </Dialog.Description>
            {/* 낮은 창에서도 닫기 단추가 보이게 목록만 스크롤한다 */}
            <ul className="grid min-h-0 gap-1 overflow-y-auto">
              {rows.map((r) => (
                <li key={r.label} className="flex items-center gap-3 text-callout">
                  <span className="min-w-0 flex-1 truncate">{r.label}</span>
                  <kbd className="text-caption text-muted-foreground tabular-nums">
                    {r.keys.join(' · ')}
                  </kbd>
                </li>
              ))}
            </ul>
            <div className="flex justify-end">
              <Button size="sm" variant="outline" onClick={onClose}>
                {t.close}
              </Button>
            </div>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  )
}

/** 문제 알리기 결과 — 저장했으면 파일 이름, 못 했으면 사유. 저장 위치 고르기는 main 의 대화상자가 맡는다 */
const ReportDialog = ({
  name,
  error,
  onRetry,
  onClose
}: {
  name: string | null
  error: ReturnType<typeof useExportDiagnostics>['error']
  onRetry: () => void
  onClose: () => void
}): React.JSX.Element => {
  const t = useT().shell.helpMenu
  return (
    <Dialog.Root open onOpenChange={(open) => !open && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className={DIALOG_OVERLAY} />
        <Dialog.Content aria-describedby="help-report-detail" className={DIALOG_CONTENT}>
          <div data-testid="help-report" className="grid gap-3">
            <Dialog.Title className="text-heading text-foreground">{t.reportTitle}</Dialog.Title>
            <Dialog.Description
              id="help-report-detail"
              className="text-callout text-muted-foreground"
            >
              {name !== null ? t.reportDone(name) : t.reportNext}
            </Dialog.Description>
            {error !== null && <ErrorNote error={error} testId="help-report-failed" />}
            <div className="flex justify-end gap-2">
              {error !== null && (
                <Button size="sm" data-testid="help-report-retry" onClick={onRetry}>
                  {t.reportRetry}
                </Button>
              )}
              <Button size="sm" variant="outline" onClick={onClose}>
                {t.close}
              </Button>
            </div>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  )
}

export const HelpMenuBody = ({
  children,
  wantOpen
}: {
  /** 눌리는 "?" 단추 — 메뉴가 이 단추에 붙는다 */
  children: React.ReactElement
  /** 받는 동안 눌렀다 — 받자마자 연다 */
  wantOpen: boolean
}): React.JSX.Element => {
  const text = useT()
  const t = text.shell.helpMenu
  const [open, setOpen] = useState(wantOpen)
  const [shortcuts, setShortcuts] = useState(false)
  const [reported, setReported] = useState(true)
  const setView = useWorkbench((s) => s.setView)
  const setTourOpen = useWorkbench((s) => s.setTourOpen)
  const exporter = useExportDiagnostics()
  // 저장했거나 실패했을 때만 결과를 말한다 — 저장 창을 취소하면 아무 말도 없다
  const result = reported ? null : (exporter.savedName ?? (exporter.error ? '' : null))
  return (
    <>
      <DropdownMenu.Root open={open} onOpenChange={setOpen}>
        <DropdownMenu.Trigger asChild>{children}</DropdownMenu.Trigger>
        <DropdownMenu.Portal>
          <DropdownMenu.Content
            align="start"
            side="right"
            sideOffset={8}
            collisionPadding={COLLISION_PADDING}
            className={MENU}
          >
            {/* 배우기(사용 안내·둘러보기·단축키) — 준비·알리기(시작하기·문제 알리기). 설정은 바로 옆 레일 칸이 맡는다 */}
            <DropdownMenu.Item
              data-testid="help-menu-guide"
              className={ITEM}
              onSelect={() => setView('guide')}
            >
              {text.views.guide}
            </DropdownMenu.Item>
            <DropdownMenu.Item
              data-testid="help-menu-tour"
              className={ITEM}
              onSelect={() => setTourOpen(true)}
            >
              {text.shell.tourPill}
            </DropdownMenu.Item>
            <DropdownMenu.Item
              data-testid="help-menu-shortcuts"
              className={ITEM}
              onSelect={() => setShortcuts(true)}
            >
              {t.shortcuts}
            </DropdownMenu.Item>
            <DropdownMenu.Separator className={SEPARATOR} />
            <DropdownMenu.Item
              data-testid="help-menu-start"
              className={ITEM}
              onSelect={() => setView('start')}
            >
              {text.views.start}
            </DropdownMenu.Item>
            <DropdownMenu.Item
              data-testid="help-menu-report"
              disabled={exporter.busy}
              className={ITEM}
              onSelect={() => {
                setReported(false)
                exporter.run()
              }}
            >
              {t.report}
            </DropdownMenu.Item>
          </DropdownMenu.Content>
        </DropdownMenu.Portal>
      </DropdownMenu.Root>
      {shortcuts && <ShortcutsDialog onClose={() => setShortcuts(false)} />}
      {result !== null && (
        <ReportDialog
          name={exporter.savedName}
          error={exporter.error}
          onRetry={exporter.run}
          onClose={() => setReported(true)}
        />
      )}
    </>
  )
}
