// 문서 자리 위 가운데 "기본 / 문서만" 전환(Onlook 의 Design / Preview 자리 — 화면 말은 "미리보기" 가 아니다: 편집 결과를 미리 보는 것으로 읽힌다). 문서 화면(views/doc-view.tsx) 안에 있어
// 다른 화면에서는 문서 자리와 같이 숨고, 보관함이 없으면 SetupGate 가 이 화면 대신 안내를 보인다.
// 문서만(코드 이름 preview) = 양옆 칸(사이드바·채팅)을 숨기고 문서만 보인다 — 나가는 길(이 전환·Esc)이 있어야 해서 그 중에도 남는다.
// 계산은 lib/preview-mode.ts, 상태는 store/doc-shell.ts — 맨 글자 단축키는 두지 않는다(편집기 입력·⌘P 와 겹친다).
import { usePreviewExit } from '../hooks/use-preview-exit'
import { cn } from '../lib/utils'
import { useT } from '../lib/i18n'
import { useWorkbench } from '../store/workbench'

const SEGMENT =
  'focus-ring tactile inline-flex h-6 items-center rounded-sm px-3 text-caption transition-colors'

export const DocModeToggle = (): React.JSX.Element => {
  const t = useT().wikiDoc.mode
  const previewing = useWorkbench((s) => s.preview !== null)
  const enterPreview = useWorkbench((s) => s.enterPreview)
  const leavePreview = useWorkbench((s) => s.leavePreview)
  // 끝나는 길(다른 화면·채팅 칸 열림·Esc·이 전환이 사라짐)은 이 훅이 건다 — 문서 화면 묶음 안이다
  usePreviewExit()
  const segment = (
    id: 'read' | 'preview',
    active: boolean,
    onClick: () => void
  ): React.JSX.Element => (
    <button
      type="button"
      data-testid={`doc-mode-${id}`}
      aria-pressed={active}
      onClick={onClick}
      className={cn(SEGMENT, active ? 'bg-accent text-foreground' : 'text-muted-foreground')}
    >
      {t[id]}
    </button>
  )
  return (
    <div className="flex shrink-0 justify-center pt-2 pb-1">
      <div
        role="group"
        aria-label={t.label}
        title={t.hint}
        className="inline-flex gap-0.5 rounded-md border border-hairline p-0.5"
      >
        {segment('read', !previewing, () => leavePreview())}
        {segment('preview', previewing, enterPreview)}
      </div>
    </div>
  )
}
