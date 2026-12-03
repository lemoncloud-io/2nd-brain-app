// 빈 탭 — 아직 아무것도 안 연 탭이 보여 주는 것. Obsidian 의 새 탭과 같은 자리다:
// 설명 대신 여기서 바로 할 수 있는 일을 단축키와 함께 세로로 세운다.
// 문서를 휴지통에 보낸 뒤에도 이 화면이다 — 그때도 다음 할 일은 같다.
import { useState } from 'react'
import { FilePlus2, Globe, ListChecks, Search, X } from 'lucide-react'
import type { LucideIcon } from 'lucide-react'
import { ErrorNote } from '../components/error-note'
import { useWorkbench } from '../store/workbench'
import { useSetup } from '../hooks/use-setup'
import { firstRunOf } from '../lib/first-run'
import { useT } from '../lib/i18n'

const isMac = navigator.userAgent.includes('Mac')
const mod = isMac ? '⌘' : 'Ctrl+'

type Action = { icon: LucideIcon; label: string; keys: string; testId: string; run: () => void }

export const BlankTab = (): React.JSX.Element => {
  const t = useT()
  const openPalette = useWorkbench((s) => s.openPalette)
  const newNote = useWorkbench((s) => s.newNote)
  const openWeb = useWorkbench((s) => s.openWeb)
  const closeTab = useWorkbench((s) => s.closeTab)
  const tabs = useWorkbench((s) => s.tabs)
  const tabAt = useWorkbench((s) => s.tabAt)
  const { journey } = useSetup()
  const [error, setError] = useState<string | null>(null)
  // 처음 2걸음이 남았을 때만 — 시작하기로 돌려보내는 줄을 세운다(지식 관리의 돌아가기 단추와 같은 판정)
  const first = firstRunOf(journey)
  const firstStepsLeft = !first.checking && !first.complete

  const actions: Action[] = [
    {
      icon: Search,
      label: t.blank.find,
      keys: `${mod}K`,
      testId: 'blank-open',
      run: () => openPalette('')
    },
    {
      icon: FilePlus2,
      label: t.blank.newNote,
      keys: '',
      testId: 'blank-new-note',
      run: () => {
        setError(null)
        void newNote().then((made) => {
          if ('error' in made) setError(made.error)
        })
      }
    },
    // 이 탭을 웹 탭으로 — 주소칸에 초점을 주고 기다린다
    {
      icon: Globe,
      label: t.web.openBlank,
      keys: '',
      testId: 'blank-web',
      run: () => openWeb(null, false)
    },
    {
      icon: X,
      label: t.blank.close,
      keys: `${mod}W`,
      testId: 'blank-close',
      run: () => closeTab(tabs[tabAt].id)
    },
    // 처음이면 2걸음으로 돌려보낸다 — 다른 줄과 같은 크기로(작은 회색 링크는 안 보였다)
    ...(firstStepsLeft
      ? [
          {
            icon: ListChecks,
            label: t.blank.firstTime,
            keys: '',
            testId: 'blank-start',
            run: () => useWorkbench.getState().setView('start')
          }
        ]
      : [])
  ]

  return (
    <div
      data-testid="blank-tab"
      className="scrollbar-thin flex min-h-0 flex-1 flex-col items-center justify-center gap-1 overflow-y-auto px-6 py-8"
    >
      {actions.map(({ icon: Icon, label, keys, testId, run }) => (
        <button
          key={testId}
          type="button"
          data-testid={testId}
          onClick={run}
          className="focus-ring tactile flex w-full max-w-xs items-center gap-3 rounded-md px-3 py-2 text-left text-callout text-muted-foreground hover:bg-accent hover:text-foreground"
        >
          <Icon className="size-4 shrink-0" aria-hidden />
          <span className="min-w-0 flex-1 truncate">{label}</span>
          {/* 단축키는 읽히되 이름을 이기지 않는다 — 같은 줄의 오른쪽 끝, 한 단계 흐리게 */}
          {keys !== '' && (
            <kbd
              title={keys}
              className="max-w-[40%] shrink-0 truncate text-micro text-muted-foreground"
            >
              {keys}
            </kbd>
          )}
        </button>
      ))}
      {error !== null && (
        <ErrorNote
          error={{ text: error, detail: null }}
          testId="blank-error"
          className="mt-3 w-full max-w-xs"
        />
      )}
    </div>
  )
}
