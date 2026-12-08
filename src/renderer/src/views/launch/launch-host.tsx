// 보관함 선언 도구 열기의 화면 — 실행 확인 대화상자와 켜는 중·못 엶 카드. 상태는 use-launchers(첫 묶음)가 들고,
// 이 조각은 띄울 것이 생길 때 받는다(App 의 lazyPart). 입력칸 단추와 채팅 AI 의 요청이 같은 대화상자를 지난다
import { useEffect, useState } from 'react'
import { Loader2, X } from 'lucide-react'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogTitle
} from '../../components/ui/alert-dialog'
import { ErrorNote } from '../../components/error-note'
import { useT } from '../../lib/i18n'
import { useLaunchers } from './use-launchers'

/** 경과 시간 m:ss */
const clock = (ms: number): string => {
  const s = Math.floor(ms / 1000)
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`
}

export const LaunchHost = (): React.JSX.Element => {
  const t = useT()
  const ask = useLaunchers((s) => s.asks[0] ?? null)
  const starting = useLaunchers((s) => s.starting)
  const failed = useLaunchers((s) => s.failed)
  const [now, setNow] = useState(() => Date.now())

  useEffect(() => {
    if (starting.length === 0) return
    const timer = setInterval(() => setNow(Date.now()), 1000)
    return () => clearInterval(timer)
  }, [starting.length])

  // 단추를 누르면 대화상자가 닫히며 onOpenChange(false) 도 온다 — 아직 묻는 중인 요청에만 한 번 답한다
  const answer = (allow: boolean): void => {
    if (ask === null) return
    const { asks, answered } = useLaunchers.getState()
    if (!asks.some((e) => e.requestId === ask.requestId)) return
    answered(ask.requestId)
    void window.api.answerLaunch(ask.requestId, allow).catch(() => undefined)
  }

  return (
    <>
      <AlertDialog
        open={ask !== null}
        onOpenChange={(open) => {
          if (!open) answer(false)
        }}
      >
        {ask && (
          <AlertDialogContent data-testid="launch-confirm">
            <AlertDialogTitle>{t.launch.confirmTitle(ask.title)}</AlertDialogTitle>
            <AlertDialogDescription>
              {ask.origin === 'agent' ? t.launch.byAgent : t.launch.byButton} {t.launch.confirmBody}
            </AlertDialogDescription>
            <details open className="text-caption" data-testid="launch-confirm-command">
              <summary className="focus-ring cursor-pointer rounded-sm text-muted-foreground">
                {t.launch.command}
              </summary>
              <pre className="mt-1 overflow-x-auto whitespace-pre-wrap text-muted-foreground">
                {ask.command.join(' ')}
                {ask.cwd !== null && '\n' + t.launch.folder(ask.cwd)}
              </pre>
            </details>
            <AlertDialogFooter>
              <AlertDialogCancel data-testid="launch-cancel" onClick={() => answer(false)}>
                {t.launch.cancel}
              </AlertDialogCancel>
              <AlertDialogAction data-testid="launch-run" onClick={() => answer(true)}>
                {t.launch.run}
              </AlertDialogAction>
            </AlertDialogFooter>
          </AlertDialogContent>
        )}
      </AlertDialog>
      {(starting.length > 0 || failed !== null) && (
        <div
          // 아래 여백 128px(bottom-32) — 채팅 칸 맨 아래 줄(모델·묻는 방식·고리·AI 연결 줄)과 입력칸의 보내기 줄 위에 선다.
          // 보내기 단추 윗선이 바닥에서 128px 안에 드는지는 e2e-web/specs/chat-launch-fit.spec.ts 가 잰다
          className="fixed right-4 bottom-32 z-50 flex w-80 flex-col gap-2"
          data-testid="launch-status"
        >
          {starting.map(({ event, since }) => (
            <div
              key={event.requestId}
              role="status"
              className="flex items-start gap-2 rounded-lg border border-hairline bg-background px-3 py-2 text-caption shadow-raised"
            >
              <Loader2 aria-hidden className="mt-0.5 size-3.5 shrink-0 animate-spin" />
              <div className="min-w-0 flex-1">
                <p>
                  {t.launch.starting(event.title)}{' '}
                  <span className="text-muted-foreground tabular-nums">
                    {clock(Math.max(0, now - since))}
                  </span>
                </p>
                <p className="text-muted-foreground">{t.launch.firstRun}</p>
              </div>
            </div>
          ))}
          {failed !== null && (
            <div
              className="flex items-start gap-2 rounded-lg border border-hairline bg-background px-3 py-2 shadow-raised"
              data-testid="launch-failed"
            >
              <div className="min-w-0 flex-1">
                <p className="text-caption">{t.launch.failed(failed.title)}</p>
                <ErrorNote
                  error={{
                    text: failed.problemText ?? t.launch.problem.other,
                    detail: failed.detail
                  }}
                />
              </div>
              <button
                type="button"
                aria-label={t.launch.close}
                className="focus-ring shrink-0 rounded text-muted-foreground hover:text-foreground"
                onClick={() => useLaunchers.getState().dismiss()}
              >
                <X className="size-3.5" aria-hidden />
              </button>
            </div>
          )}
        </div>
      )}
    </>
  )
}
