import { useCallback, useEffect, useRef, useState } from 'react'
import { CheckCircle2, FileDown, LoaderCircle, TriangleAlert } from 'lucide-react'
import type { AddResult } from '../../../shared/ipc-contract'
import { Button } from '../components/ui/button'
import { ResultCard } from '../components/result-card'
import { Input } from '../components/ui/input'
import { cn } from '../lib/utils'
import { errorLine } from '../lib/user-error'
import { useT } from '../lib/i18n'
import { DROP_ZONE_ATTR, useDropPaths } from '../lib/drop-paths'
import { addFailed, clipPath, fileName } from '../lib/clip-path'

/** 파일 놓기 + URL 붙여넣기 */
export const ClipInputs = (): React.JSX.Element => {
  const t = useT()
  const [url, setUrl] = useState('')
  const [urlBusy, setUrlBusy] = useState(false)
  const [results, setResults] = useState<{ name: string; result: AddResult }[]>([])
  const [dragOver, setDragOver] = useState(false)
  const [adding, setAdding] = useState(false)
  const zone = useRef<HTMLDivElement>(null)
  // 놓기·고르기가 겹치면 늦게 끝난 쪽이 먼저 결과를 지운다 — 렌더 전 두 번 놓기도 막는다
  const addingRef = useRef(false)

  // 위키 초안이 시작되면 넣은 결과를 내린다 — 자료가 초안으로 넘어간 뒤에도 "넣었어요" 가 남아 할 일처럼 읽혔다
  useEffect(() => window.api.onIngestEvent(() => setResults((now) => (now.length ? [] : now))), [])

  const show = useCallback((next: { name: string; result: AddResult }[]): void => {
    setResults(next)
  }, [])

  // 여러 파일을 한 번에 — 하나씩 넣고 파일마다 결과를 보인다(PDF 글자 뽑기가 몇 초 걸릴 수 있다).
  // 경로는 고르기 창이나 창에 놓기에서만 온다 — 웹뷰 파일 객체에는 경로가 없다
  const addPaths = async (paths: string[]): Promise<void> => {
    if (paths.length === 0 || addingRef.current) return
    addingRef.current = true
    setAdding(true)
    const next: { name: string; result: AddResult }[] = []
    try {
      for (const path of paths) {
        next.push({ name: fileName(path), result: await clipPath(path) })
      }
    } finally {
      addingRef.current = false
      setAdding(false)
      show(next)
    }
  }

  // 놓인 파일은 Tauri 놓기 이벤트가 경로로 건넨다 — DOM 놓기는 강조만 끈다
  const onDrop = (e: React.DragEvent): void => {
    e.preventDefault()
    setDragOver(false)
  }
  useDropPaths(zone, (paths) => void addPaths(paths))

  const pick = (): void => {
    if (addingRef.current) return
    window.api
      .pickFiles()
      .then(addPaths)
      .catch((error: unknown) =>
        show([
          {
            name: t.sources.clip.pick,
            result: addFailed(error)
          }
        ])
      )
  }

  // 주소 보내기 — 단추와 Enter(폼 제출)가 같은 길이다
  const submitUrl = useCallback((): void => {
    // 앞뒤 공백은 버튼만 켠다 — 보낼 때는 뗀다. 끝날 때까지 한 번만 나간다
    const trimmed = url.trim()
    if (trimmed === '' || urlBusy) return
    setUrlBusy(true)
    window.api
      .clipUrl(trimmed)
      .then((result) => {
        show([{ name: trimmed, result }])
        // 넣은 주소는 칸에서 뺀다 — 실패면 고쳐 다시 보낼 수 있게 둔다
        if (result.ok) setUrl('')
      })
      .catch((error: unknown) =>
        show([
          {
            name: trimmed,
            result: addFailed(error)
          }
        ])
      )
      .finally(() => setUrlBusy(false))
  }, [url, urlBusy, show])

  return (
    <>
      {/* 주 행동은 주소 넣기 — 파일은 아래 놓는 자리 안의 고르기로. 놓는 자리가 화면을 차지하던 것을 줄였다(2026-12-02) */}
      <form
        data-testid="clip-url-form"
        className="flex flex-col gap-1"
        onSubmit={(e) => {
          e.preventDefault()
          submitUrl()
        }}
      >
        <div className="flex gap-2">
          <Input
            data-testid="clip-url"
            aria-label={t.sources.clip.urlLabel}
            placeholder={t.sources.clip.urlPlaceholder}
            value={url}
            onChange={(e) => setUrl(e.target.value)}
          />
          <Button
            type="submit"
            data-testid="clip-url-button"
            disabled={url.trim() === '' || urlBusy}
          >
            {urlBusy ? t.sources.clip.fetching : t.sources.clip.fetch}
          </Button>
        </div>
        {url.trim() === '' && !urlBusy && (
          <p className="text-caption text-muted-foreground">{t.sources.clip.urlHint}</p>
        )}
      </form>
      {/* 놓는 자리는 단추가 아니다 — 안의 "파일 고르기" 가 키보드 길이라 중첩 상호작용이 없다 */}
      <div
        ref={zone}
        data-testid="clip-drop"
        {...{ [DROP_ZONE_ATTR]: '' }}
        onDragOver={(e) => {
          e.preventDefault()
          setDragOver(true)
        }}
        onDragLeave={() => setDragOver(false)}
        onDrop={onDrop}
        className={cn(
          'flex flex-col items-center justify-center gap-2 rounded-lg border border-dashed px-4 py-5 text-callout',
          dragOver
            ? 'border-primary bg-primary/10 text-foreground'
            : 'border-muted-foreground/40 bg-well text-muted-foreground'
        )}
      >
        <span className="flex items-center gap-2" role={adding ? 'status' : undefined}>
          {adding ? (
            <LoaderCircle className="size-4 animate-spin" aria-hidden />
          ) : (
            <FileDown className="size-4" aria-hidden />
          )}
          {adding ? t.sources.clip.adding : t.sources.clip.drop}
        </span>
        <Button
          size="sm"
          variant="outline"
          data-testid="clip-pick"
          disabled={adding}
          onClick={pick}
        >
          {t.sources.clip.pick}
        </Button>
        {/* 종류는 사람 말로 — ".md·.txt" 같은 확장자 나열은 개발자 말이다 */}
        <span className="text-caption">{t.sources.clip.types}</span>
      </div>
      {results.length > 0 && (
        <ResultCard
          actions={
            <Button
              size="sm"
              variant="ghost"
              data-testid="clip-results-clear"
              onClick={() => setResults([])}
            >
              {t.sources.clip.clearResults}
            </Button>
          }
        >
          <ul className="flex min-w-0 flex-col gap-1">
            {results.map(({ name, result }, index) => (
              <li
                key={index}
                data-testid="clip-result"
                className={cn(
                  'flex min-w-0 items-start gap-1.5 wrap-anywhere text-callout',
                  result.ok ? 'text-label' : 'text-destructive'
                )}
              >
                {result.ok ? (
                  <CheckCircle2 aria-hidden className="mt-0.5 size-4 shrink-0" />
                ) : (
                  <TriangleAlert aria-hidden className="mt-0.5 size-4 shrink-0" />
                )}
                <span className="min-w-0">
                  {result.ok
                    ? t.sources.clip.added(fileName(result.path))
                    : `${name} — ${errorLine(result.reason, t.sources.clip.failed)}`}
                </span>
              </li>
            ))}
          </ul>
        </ResultCard>
      )}
    </>
  )
}

/** 넣기 칸 — 자료 구역이 제목과 순서를 쥐고, 여기는 끌어다 놓기·파일 고르기·주소만 그린다 */
export function ClipSection(): React.JSX.Element {
  return (
    <div className="flex flex-col gap-3">
      <ClipInputs />
    </div>
  )
}
