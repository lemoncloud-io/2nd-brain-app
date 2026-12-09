// 대화 메시지 줄의 작은 조각 — 참조 칩·답 아래 실행 카드·답을 기다리는 줄·답하는 중 걸린 시간.
import { useEffect, useState } from 'react'
import { ArrowUpRight, ChevronRight, FileText } from 'lucide-react'
import { folderLabel, shortLabel } from '../../lib/vault-path'
import { suggestActions, type ChatAction } from '../../lib/chat-actions'
import { cn } from '../../lib/utils'
import { useWorkbench } from '../../store/workbench'
import { useT } from '../../lib/i18n'
import { formatElapsed } from '../../lib/elapsed'

/** 답이 참고한 페이지 — 흐린 글 "참고한 페이지" 뒤에 칩이 붙는다. 칩을 누르면 옆 칸에서 읽는다 */
export const RefChips = ({ rels }: { rels: string[] }): React.JSX.Element | null => {
  const t = useT()
  const openPeek = useWorkbench((s) => s.openPeek)
  // 지금 옆 칸에서 읽는 근거 — 눌림으로 보인다(어느 칩을 읽고 있는지)
  const reading = useWorkbench((s) => s.peek?.rel ?? null)
  if (rels.length === 0) return null
  return (
    <div className="flex flex-wrap items-center gap-1.5" data-testid="chat-refs">
      <span className="text-caption text-muted-foreground">{t.chatView.turn.looked}</span>
      {rels.map((rel) => (
        <button
          key={rel}
          type="button"
          aria-pressed={reading === rel}
          // 답은 줄 없이 페이지를 댄다 — 참고한 페이지가 "전체를 참고했어요" 를 알린다
          onClick={() => openPeek(rel, null, true)}
          // 칩은 바로 위 폴더와 이름만 — 깊은 경로를 다 늘어놓으면 칩 여러 개가 입력칸을 밀어내는 벽이 된다.
          // 전체 자리는 올려 두면 보인다
          title={folderLabel(rel)}
          className={cn(
            'focus-ring tactile inline-flex max-w-full min-w-0 items-center gap-1.5 rounded-md border px-2 py-0.5 text-caption text-label hover:bg-accent',
            reading === rel ? 'border-foreground/30 bg-accent' : 'border-hairline'
          )}
        >
          <FileText aria-hidden className="size-3 shrink-0 text-muted-foreground" />
          <span className="truncate">{shortLabel(rel)}</span>
        </button>
      ))}
    </div>
  )
}

/**
 * 답 아래 실행 카드 — 채팅이 쓰는 것은 노트뿐이다(노트 실행은 Rust 쪽 채팅 크레이트가 한다). 위키화·클리핑 같은 일은 여기서 건다.
 * 누르면 기존 경로를 그대로 부른다: 위키화는 requestIngest, 문서 열기는 openFile, 나머지는 그 탭으로 옮긴다.
 */
export const ActionCards = ({ question }: { question: string }): React.JSX.Element | null => {
  const t = useT()
  const openKnowledge = useWorkbench((s) => s.openKnowledge)
  const requestIngest = useWorkbench((s) => s.requestIngest)
  const openFile = useWorkbench((s) => s.openFile)
  const actions = suggestActions(question)
  if (actions.length === 0) return null
  const run = ({ id, rel }: ChatAction): void => {
    if (id === 'ingest') {
      requestIngest()
      return
    }
    if (id === 'open') {
      if (rel) openFile(rel)
      return
    }
    openKnowledge(
      id === 'clip' ? 'sources' : id === 'review' ? 'review' : id === 'graph' ? 'graph' : 'lint'
    )
  }
  return (
    // 다음 행동은 제목·설명이 있는 카드 — 누르면 지금과 같은 경로를 그대로 부른다
    <div className="flex flex-col gap-1.5" data-testid="chat-actions">
      {actions.map((action) => (
        <button
          key={action.id}
          type="button"
          data-testid={`chat-action-${action.id}`}
          onClick={() => run(action)}
          className="focus-ring tactile group/action flex w-full items-center gap-3 rounded-lg border border-hairline px-3 py-2.5 text-left hover:bg-accent"
        >
          <span className="flex min-w-0 flex-1 flex-col gap-0.5">
            <span className="text-callout font-medium text-foreground">{action.label}</span>
            <span className="text-caption text-muted-foreground">
              {t.chatView.turn.actionHints[action.id]}
            </span>
          </span>
          <span
            aria-hidden
            className="flex size-9 shrink-0 items-center justify-center rounded-md bg-accent text-muted-foreground group-hover/action:bg-background group-hover/action:text-foreground"
          >
            <ArrowUpRight className="size-4" />
          </span>
        </button>
      ))}
    </div>
  )
}

/** 답의 첫 글자를 기다리는 동안 보이는 "생각하는 중" 줄. 대화 기록(log)이 aria-busy 라 화면 읽기 프로그램은 읽지 않는다 */
export const ThinkingRow = (): React.JSX.Element => {
  const t = useT()
  return (
    <p className="text-callout text-muted-foreground" data-testid="chat-typing" aria-hidden>
      <span className="shimmer">{t.chat.thinkingActive}</span>
    </p>
  )
}

/** 답하는 중인 턴의 걸린 시간 — 1초마다 다시 센다. 시작 시각을 모르면 줄을 그리지 않는다 */
export const LiveElapsed = ({
  since
}: {
  since: () => number | null
}): React.JSX.Element | null => {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    // 안 보이는 창에서는 다시 그리지 않는다 — 시작 시각에서 세므로 돌아오면 바로 맞는 값이다(hooks/use-elapsed.ts 와 같은 규칙)
    const id = window.setInterval(() => {
      if (!document.hidden) setNow(Date.now())
    }, 1000)
    return () => window.clearInterval(id)
  }, [])
  const start = since()
  if (start === null) return null
  return (
    <p
      data-testid="chat-live-elapsed"
      className="px-1 text-caption text-muted-foreground tabular-nums"
    >
      {formatElapsed(Math.max(0, Math.floor((now - start) / 1000)))}
    </p>
  )
}
/**
 * 답 턴의 실행 단계 — 도구를 쓴 만큼 "N단계 실행" 접힌 맨글 한 줄(아이콘 없이 답 글 사이에 눕는다). 펴면 단계마다 한 줄.
 * 펼침 화살표는 올리거나 폈을 때만 보인다.
 * 단계가 없으면 줄을 세우지 않는다 — "0단계 실행" 은 뜻 없는 줄이다
 */
export const TurnSteps = ({ steps }: { steps: string[] }): React.JSX.Element | null => {
  const t = useT()
  if (steps.length === 0) return null
  return (
    <details data-testid="chat-steps" className="group/steps text-callout text-muted-foreground">
      <summary className="focus-ring inline-flex cursor-pointer list-none items-center gap-1 rounded-sm hover:text-foreground [&::-webkit-details-marker]:hidden">
        {t.chatView.turn.steps(steps.length)}
        <ChevronRight
          aria-hidden
          className="size-3 opacity-0 transition group-hover/steps:opacity-100 group-has-[:focus-visible]/steps:opacity-100 group-open/steps:rotate-90 group-open/steps:opacity-100"
        />
      </summary>
      <ol className="mt-1.5 flex flex-col gap-0.5 border-l border-hairline pl-3 text-caption">
        {steps.map((step, i) => (
          <li key={i} className="truncate" title={step}>
            {step}
          </li>
        ))}
      </ol>
    </details>
  )
}
