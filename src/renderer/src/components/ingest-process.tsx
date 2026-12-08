import { useEffect, useRef } from 'react'
import {
  Check,
  Circle,
  CircleAlert,
  Equal,
  LoaderCircle,
  Minus,
  type LucideIcon
} from 'lucide-react'
import type { DraftSource, DraftSourceState } from '../../../shared/ipc-contract'
import type { LivePiece } from '../lib/ingest-live'
import { cn } from '../lib/utils'
import { useT } from '../lib/i18n'

const STATE_ICON: Record<DraftSourceState, { icon: LucideIcon; tone: string }> = {
  waiting: { icon: Circle, tone: 'text-muted-foreground' },
  writing: { icon: LoaderCircle, tone: 'text-primary-ink animate-spin motion-reduce:animate-none' },
  done: { icon: Check, tone: 'text-success' },
  empty: { icon: Minus, tone: 'text-muted-foreground' },
  failed: { icon: CircleAlert, tone: 'text-destructive' },
  skipped: { icon: Equal, tone: 'text-muted-foreground' }
}

type IngestProcessProps = {
  id: string
  sources: DraftSource[]
  live: LivePiece[]
  /** 글 상자는 도는 동안만 — 끝나면 자료 목록(만든 페이지 제목)만 남긴다 */
  running: boolean
}

// 위키 초안 과정 — 자료마다의 형편과 AI가 지금 쓰는 글. 지금 단계 줄의 "과정 보기" 로 편다
export const IngestProcess = ({
  id,
  sources,
  live,
  running
}: IngestProcessProps): React.JSX.Element => {
  const t = useT()
  const liveRef = useRef<HTMLDivElement>(null)
  // 글이 늘면 끝으로 따라간다
  useEffect(() => {
    const box = liveRef.current
    if (box) box.scrollTop = box.scrollHeight
  }, [live])

  return (
    <div
      id={id}
      role="region"
      aria-label={t.sources.ingest.processLabel}
      data-testid="ingest-process"
      className="flex flex-col gap-3 rounded-md border border-hairline px-3 py-2.5"
    >
      <ul className="flex flex-col gap-1.5">
        {sources.map((source) => {
          const { icon: Icon, tone } = STATE_ICON[source.state]
          return (
            <li
              key={source.name}
              data-testid="ingest-source"
              data-state={source.state}
              className="flex items-start gap-1.5"
            >
              <Icon aria-hidden className={cn('mt-0.5 size-3.5 shrink-0', tone)} />
              <div className="min-w-0">
                <p className="text-caption text-foreground wrap-anywhere">{source.title}</p>
                <p className="text-micro text-muted-foreground wrap-anywhere">
                  {t.sources.ingest.sourceState[source.state]}
                  {source.pages.length > 0 &&
                    ` · ${t.sources.ingest.sourcePages(source.pages.join(', '))}`}
                </p>
              </div>
            </li>
          )
        })}
      </ul>
      {running && (
        <section>
          <h3 className="mb-1 text-micro text-muted-foreground">{t.sources.ingest.liveTitle}</h3>
          <div
            ref={liveRef}
            data-testid="ingest-live"
            className="scrollbar-thin max-h-56 overflow-y-auto whitespace-pre-wrap wrap-anywhere font-mono text-micro select-text"
          >
            {live.length === 0 ? (
              <span className="text-muted-foreground">{t.sources.ingest.liveEmpty}</span>
            ) : (
              live.map((piece, index) => (
                <p
                  key={index}
                  className={
                    piece.kind === 'thinking' ? 'text-muted-foreground italic' : 'text-foreground'
                  }
                >
                  {piece.text}
                </p>
              ))
            )}
          </div>
        </section>
      )}
    </div>
  )
}
