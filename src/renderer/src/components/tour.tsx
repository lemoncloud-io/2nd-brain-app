// 소개 투어 — 앱 화면 그림 + 제목 + 설명, 점 진행, 건너뛰기·뒤로·다음(마지막은 시작)(2026-12-08 Onlook 레퍼런스).
// 사용 안내의 "소개 투어 보기"·사이드바 둘러보기 알약에서 열고, 첫 준비를 마친 뒤 한 번 저절로 열린다(start-landing.tsx).
// 그림은 웹 e2e 가짜 보관함 화면을 찍은 것이다(scripts/capture-ui-shots.mjs) — 화면을 바꾸면 다시 찍는다.
// 쓸 때 받는 조각이다(App lazyPart) — 첫 화면 묶음에 싣지 않는다. Esc·바깥 누르기로 닫히고 초점은 대화상자 안에 갇힌다
import { useState } from 'react'
import { Dialog } from 'radix-ui'
import askShot from '../assets/tour-ask.webp'
import chatShot from '../assets/tour-chat.webp'
import ingestShot from '../assets/tour-ingest.webp'
import reviewShot from '../assets/tour-review.webp'
import sourcesShot from '../assets/tour-sources.webp'
import teamShot from '../assets/tour-team.webp'
import vaultShot from '../assets/tour-vault.webp'
import { useT } from '../lib/i18n'
import { cn } from '../lib/utils'
import { useWorkbench } from '../store/workbench'
import { Button } from './ui/button'

const STEPS = ['vault', 'sources', 'ingest', 'review', 'chat', 'ask', 'team'] as const
type TourStep = (typeof STEPS)[number]

const SHOTS: Record<TourStep, string> = {
  vault: vaultShot,
  sources: sourcesShot,
  ingest: ingestShot,
  review: reviewShot,
  chat: chatShot,
  ask: askShot,
  team: teamShot
}

export const Tour = (): React.JSX.Element => {
  const t = useT()
  const setTourOpen = useWorkbench((s) => s.setTourOpen)
  const [at, setAt] = useState(0)
  const id = STEPS[at]!
  const last = at === STEPS.length - 1
  // 네 걸음은 사용 안내 흐름과 같은 글이다
  const { flow } = t.guide
  const text: Record<TourStep, { title: string; body: string }> = {
    vault: t.tour.vault,
    sources: flow.sources,
    ingest: flow.ingest,
    review: flow.review,
    chat: flow.chat,
    ask: t.tour.ask,
    team: t.tour.team
  }
  const step = text[id]
  const close = (): void => setTourOpen(false)

  return (
    <Dialog.Root open onOpenChange={(open) => !open && close()}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-[hsl(var(--shadow-color)/0.6)] animate-in fade-in-0 duration-150" />
        <Dialog.Content
          data-testid="tour"
          aria-label={t.tour.label}
          className="fixed top-1/2 left-1/2 z-50 flex max-h-[calc(100dvh-2rem)] w-[min(30rem,calc(100vw-2rem))] flex-col -translate-x-1/2 -translate-y-1/2 overflow-hidden rounded-xl border border-hairline bg-elevated text-foreground shadow-overlay outline-none animate-in fade-in-0 zoom-in-95 duration-150"
        >
          {/* 그림 — 단계마다 그 자리만 잘라 폭 가득(scripts/capture-ui-shots.mjs). 낮은 창에서는 그림을 줄이고 글·단추를 남긴다 */}
          <div className="min-h-0 shrink overflow-hidden border-b border-hairline bg-neutral-950">
            <img
              data-testid="tour-image"
              src={SHOTS[id]}
              alt={t.tour.imageAlt(step.title)}
              className="aspect-[8/5] w-full object-cover object-top"
            />
          </div>
          <div className="flex shrink-0 flex-col gap-1.5 overflow-y-auto px-6 pt-5 pb-5">
            <p className="sr-only" aria-live="polite">
              {t.tour.position(at + 1, STEPS.length)}
            </p>
            <Dialog.Title className="text-heading">{step.title}</Dialog.Title>
            <Dialog.Description className="min-h-[2lh] text-callout break-keep text-muted-foreground">
              {step.body}
            </Dialog.Description>
            <div className="mt-5 flex items-center gap-2">
              {/* 점 — 지금 단계만 긴 알약 */}
              <ol aria-hidden className="flex items-center gap-1.5">
                {STEPS.map((s, i) => (
                  <li
                    key={s}
                    data-testid="tour-dot"
                    data-current={i === at || undefined}
                    className={cn(
                      'h-1.5 rounded-full transition-[width,background-color] duration-200 motion-reduce:transition-none',
                      i === at ? 'w-4 bg-foreground' : 'w-1.5 bg-muted-foreground/40'
                    )}
                  />
                ))}
              </ol>
              {/* 단추는 자리마다 한 벌 — 바뀌어도 초점이 대화상자 밖으로 떨어지지 않는다 */}
              <div className="ml-auto flex items-center gap-2">
                <Button
                  variant="ghost"
                  size="sm"
                  data-testid={at === 0 ? 'tour-skip' : 'tour-back'}
                  onClick={at === 0 ? close : () => setAt(at - 1)}
                >
                  {at === 0 ? t.tour.skip : t.tour.back}
                </Button>
                <Button
                  size="sm"
                  data-testid={last ? 'tour-done' : 'tour-next'}
                  onClick={last ? close : () => setAt(at + 1)}
                >
                  {last ? t.tour.done : t.tour.next}
                </Button>
              </div>
            </div>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  )
}
