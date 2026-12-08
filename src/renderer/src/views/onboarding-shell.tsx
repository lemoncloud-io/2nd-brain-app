// 첫 실행 덮개(Onlook 레퍼런스 — 2026-12-08) — 창 전체를 덮는 좌우 반반.
// 왼쪽: 로고·언어 · 큰 질문 하나와 그 답(버튼) · 아래 단계 막대와 뒤로/계속. 오른쪽: 어두운 바탕 위에 떠 있는 Doki 화면 그림.
// 준비(AI 연결·보관함)가 끝나면 걷힌다 — 끝낸 사람이 설정 → 시작하기로 오면 덮개 없이 시작하기 화면이다(start-view.tsx).
// Radix 대화상자로 body 아래 포털에 그린다 — 뒤 셸은 화면 읽기·Tab·포인터에서 빠지고(초점은 덮개 안에 갇힌다),
// 뷰 칸의 container 상자가 fixed 의 기준이 되지 않는다. role=dialog 는 웹 탭(자식 webview)을 덮개 밑으로 내린다(use-web-overlay).
// 닫는 길은 없다 — Esc·바깥 누르기로 걷히지 않고 준비를 마쳐야 걷힌다.
import { ArrowLeft, ArrowRight } from 'lucide-react'
import { Dialog } from 'radix-ui'
import mockup from '../assets/onboarding-mockup.webp'
import { BrandMark } from '../components/brand-mark'
import { Button } from '../components/ui/button'
import { WINDOW_BAR_HEIGHT } from '../components/layout/shell-fit'
import { useT } from '../lib/i18n'

export const OnboardingShell = ({
  header,
  position,
  question,
  children,
  steps,
  onBack,
  onNext
}: {
  /** 로고 오른쪽 — 언어 고르기 */
  header: React.ReactNode
  /** "5단계 중 2단계" */
  position: string
  /** 이 화면의 질문 하나 — 화면의 유일한 h1 */
  question: string
  /** 질문의 답(버튼·칩·카드) */
  children: React.ReactNode
  /** 단계 막대 — 끝낸 단계를 눌러 다시 연다 */
  steps: React.ReactNode
  /** 앞 단계로 — 없으면 단추를 내지 않는다 */
  onBack?: () => void
  /** 다시 연 단계에서 지금 단계로 돌아간다 — 지금 단계는 답을 고르면 스스로 넘어가 계속이 없다 */
  onNext?: () => void
}): React.JSX.Element => {
  const t = useT()
  return (
    <Dialog.Root open>
      <Dialog.Portal>
        <Dialog.Content
          data-testid="onboarding"
          aria-label={t.onboarding.shellLabel}
          aria-describedby={undefined}
          onEscapeKeyDown={(event) => event.preventDefault()}
          onPointerDownOutside={(event) => event.preventDefault()}
          onInteractOutside={(event) => event.preventDefault()}
          className="fixed inset-0 z-50 grid bg-background outline-none md:grid-cols-2"
        >
          {/* macOS 신호등 줄 — 덮개 위에서도 창을 끌 수 있다 */}
          <div
            data-tauri-drag-region
            aria-hidden
            className="absolute inset-x-0 top-0 z-10"
            style={{ height: WINDOW_BAR_HEIGHT }}
          />
          <section className="flex min-h-0 flex-col overflow-y-auto px-10 pt-12 pb-8">
            <div className="flex items-center gap-2.5">
              <BrandMark size={28} />
              <span className="text-heading">Doki</span>
              <div className="ml-auto">{header}</div>
            </div>
            {/* 질문은 단계마다 같은 높이에서 시작한다 — 가운데 맞춤이면 답 길이에 따라 위아래로 뛴다 */}
            <div className="mt-[12vh] mb-auto flex w-full max-w-md flex-col gap-6 pb-10">
              <p className="text-caption text-muted-foreground tabular-nums">{position}</p>
              <Dialog.Title asChild>
                <h1 className="text-title text-balance">{question}</h1>
              </Dialog.Title>
              <div data-testid="onboarding-answer">{children}</div>
            </div>
            {/* 막대는 가운데 고정 — 뒤로·계속이 생기고 없어져도 움직이지 않는다 */}
            <div className="grid grid-cols-[1fr_auto_1fr] items-center gap-3">
              {onBack ? (
                <Button
                  variant="ghost"
                  size="sm"
                  data-testid="onboarding-back"
                  onClick={onBack}
                  className="justify-self-start"
                >
                  <ArrowLeft aria-hidden /> {t.onboarding.back}
                </Button>
              ) : (
                <span />
              )}
              {steps}
              {onNext ? (
                <Button
                  size="sm"
                  data-testid="onboarding-next"
                  onClick={onNext}
                  className="justify-self-end"
                >
                  {t.onboarding.next} <ArrowRight aria-hidden />
                </Button>
              ) : (
                <span />
              )}
            </div>
          </section>
          {/* 오른쪽 그림 — 좁은 창에서는 질문만 남긴다 */}
          <div className="relative hidden min-h-0 items-center justify-center overflow-hidden border-l border-hairline bg-neutral-950 md:flex dark:bg-neutral-900">
            <div className="flex w-[86%] flex-col">
              <img
                data-testid="onboarding-mockup"
                src={mockup}
                alt={t.onboarding.mockupAlt}
                className="w-full rounded-xl shadow-2xl ring-1 ring-white/10"
              />
              {/* 아래 반사 — 그림을 뒤집어 아래로 흐리게 */}
              <img
                src={mockup}
                alt=""
                aria-hidden
                className="mt-2 h-24 w-full -scale-y-100 rounded-xl object-cover object-bottom opacity-20 [mask-image:linear-gradient(to_top,black,transparent)]"
              />
            </div>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  )
}
