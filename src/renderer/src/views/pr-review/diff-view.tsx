// 확인 요청 한 파일의 바뀐 줄 — 추가는 추가 색(--added) 바탕, 삭제는 빨강 바탕, 앞뒤 줄은 그대로. 줄 번호는 예전·지금 두 칸.
// 큰 파일이 화면을 세우지 않게 처음 PAGE_LINES 줄만 그리고 "더 보기" 로 늘린다. 접은 파일은 줄을 그리지 않는다.
import { useState } from 'react'
import type { PrDiffLine, PrFile } from '../../../../shared/ipc-contract'
import { Button } from '../../components/ui/button'
import { cn } from '../../lib/utils'
import { useT } from '../../lib/i18n'
import { PAGE_LINES, lineTone, visibleHunks } from './diff-lines'

const Row = ({ line }: { line: PrDiffLine }): React.JSX.Element => {
  const t = useT()
  const sign = line.kind === 'add' ? '+' : line.kind === 'del' ? '-' : ' '
  return (
    <div
      data-testid="pr-line"
      data-kind={line.kind}
      className={cn('flex font-mono text-caption', lineTone(line.kind))}
    >
      <span className="w-12 shrink-0 select-none px-2 text-right text-muted-foreground">
        {line.old ?? ''}
      </span>
      <span className="w-12 shrink-0 select-none px-2 text-right text-muted-foreground">
        {line.new ?? ''}
      </span>
      <span aria-hidden className="w-4 shrink-0 select-none text-muted-foreground">
        {sign}
      </span>
      <span className="min-w-0 flex-1 whitespace-pre-wrap wrap-anywhere pr-3">
        {line.kind === 'add' && <span className="sr-only">{t.prReview.added}: </span>}
        {line.kind === 'del' && <span className="sr-only">{t.prReview.removed}: </span>}
        {line.text}
      </span>
    </div>
  )
}

export const DiffView = ({
  file,
  initiallyOpen = true
}: {
  file: PrFile
  initiallyOpen?: boolean
}): React.JSX.Element => {
  const t = useT()
  const [open, setOpen] = useState(initiallyOpen)
  const [limit, setLimit] = useState(PAGE_LINES)
  const { hunks, left } = open ? visibleHunks(file, limit) : { hunks: [], left: 0 }
  return (
    <section
      className="overflow-hidden rounded-md border border-hairline"
      data-testid="pr-file"
      aria-label={file.path}
    >
      <div className="flex items-center gap-2 border-b border-hairline bg-accent px-3 py-2 text-caption">
        <span className="shrink-0 text-muted-foreground">{t.prReview.status[file.status]}</span>
        <span className="min-w-0 flex-1 truncate font-mono" title={file.path}>
          {file.previousPath !== null && file.previousPath !== file.path
            ? `${file.previousPath} → ${file.path}`
            : file.path}
        </span>
        <span className="shrink-0 text-muted-foreground">
          {t.prReview.counts(file.additions, file.deletions)}
        </span>
        {file.hunks.length > 0 && (
          <Button
            variant="ghost"
            size="sm"
            aria-expanded={open}
            onClick={() => setOpen((v) => !v)}
            data-testid="pr-file-toggle"
          >
            {open ? t.prReview.hideFile : t.prReview.showFile}
          </Button>
        )}
      </div>
      {file.patch === 'too-large' && (
        <p className="px-3 py-2 text-caption text-muted-foreground">{t.prReview.tooLarge}</p>
      )}
      {hunks.map((hunk, at) => (
        <div key={at}>
          <p className="bg-accent/50 px-3 py-0.5 font-mono text-micro text-muted-foreground">
            {hunk.header}
          </p>
          {hunk.lines.map((line, i) => (
            <Row key={i} line={line} />
          ))}
        </div>
      ))}
      {open && left > 0 && (
        <div className="px-3 py-2">
          <Button
            variant="outline"
            size="sm"
            onClick={() => setLimit((n) => n + PAGE_LINES)}
            data-testid="pr-more-lines"
          >
            {t.prReview.more(left)}
          </Button>
        </div>
      )}
      {open && left === 0 && file.patch === 'cut' && (
        <p className="px-3 py-2 text-caption text-muted-foreground">{t.prReview.cut}</p>
      )}
    </section>
  )
}
