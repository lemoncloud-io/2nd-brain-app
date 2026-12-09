// 사용 안내 — 비개발자가 Doki 를 혼자 쓰게 돕는 한 장. 매일 쓰는 흐름(걸음마다 그 화면으로 가는 단추)·화면 둘러보기·
// 자주 묻는 질문. 사이드바(설정 위)·시작하기의 처음 2걸음 끝에서 연다 — 첫 실행은 이 장이 아니라 첫 실행 덮개로 연다(2026-12-08).
// 준비가 안 끝났으면 맨 위에서 시작하기로 보낸다 — 걸음 단추는 준비 뒤에야 쓸모가 있다.
import { ArrowRight, ListChecks, Play } from 'lucide-react'
import { ViewBody, ViewHeader } from '../components/layout/view'
import { Button } from '../components/ui/button'
import { useSetup } from '../hooks/use-setup'
import { useT } from '../lib/i18n'
import { setupComplete } from '../lib/start-steps'
import { useWorkbench } from '../store/workbench'

type StepId = 'sources' | 'ingest' | 'review' | 'chat'
const STEPS: readonly StepId[] = ['sources', 'ingest', 'review', 'chat']

export const GuideView = (): React.JSX.Element => {
  const t = useT()
  const guide = t.guide
  const { engine, vault } = useSetup()
  const ready = setupComplete({ engine, vault })
  // 읽는 동안에는 준비 전이라고 말하지 않는다 — 준비를 끝낸 사람에게 그 줄이 깜빡인다
  const checking = engine === 'checking' || vault === 'checking'
  const setView = useWorkbench((s) => s.setView)
  const openKnowledge = useWorkbench((s) => s.openKnowledge)
  const openChat = useWorkbench((s) => s.openChat)
  const setTourOpen = useWorkbench((s) => s.setTourOpen)
  // 걸음마다 그 일을 하는 자리 — 자료·승인은 지식 관리 구역, 위키 초안·채팅은 오른쪽 칸 탭
  const go: Record<StepId, () => void> = {
    sources: () => openKnowledge('sources'),
    ingest: () => openChat('ingest', { focus: true }),
    review: () => openKnowledge('review'),
    chat: () => openChat('chat', { focus: true })
  }

  return (
    <>
      <ViewHeader title={guide.title} description={guide.description} />
      <ViewBody width="reading">
        {!ready && !checking && (
          <section
            data-testid="guide-setup"
            className="flex flex-col items-start gap-3 rounded-lg border border-hairline p-4"
          >
            <p className="text-callout text-label">{guide.setupFirst}</p>
            <Button size="sm" data-testid="guide-start" onClick={() => setView('start')}>
              <ListChecks aria-hidden /> {guide.startSetup}
            </Button>
          </section>
        )}

        <section data-testid="guide-flow" aria-labelledby="guide-flow-title">
          <h2 id="guide-flow-title" className="text-heading">
            {guide.flow.title}
          </h2>
          <p className="mt-1 text-callout text-muted-foreground">{guide.flow.lead}</p>
          <ol className="mt-4 flex flex-col gap-4">
            {STEPS.map((id, index) => {
              const step = guide.flow[id]
              return (
                <li key={id} data-testid={`guide-step-${id}`} className="flex gap-3">
                  <span
                    aria-hidden
                    className="flex size-6 shrink-0 items-center justify-center rounded-full bg-muted text-caption tabular-nums"
                  >
                    {index + 1}
                  </span>
                  <div className="flex min-w-0 flex-col items-start gap-1.5">
                    <h3 className="text-callout font-semibold">{step.title}</h3>
                    <p className="text-callout text-label">{step.body}</p>
                    <Button
                      variant="outline"
                      size="sm"
                      data-testid={`guide-go-${id}`}
                      onClick={go[id]}
                    >
                      {step.go} <ArrowRight aria-hidden />
                    </Button>
                  </div>
                </li>
              )
            })}
          </ol>
        </section>

        <section
          data-testid="guide-tour"
          aria-labelledby="guide-tour-title"
          className="border-t border-hairline pt-6"
        >
          <h2 id="guide-tour-title" className="text-heading">
            {guide.tour.title}
          </h2>
          <Button
            variant="outline"
            size="sm"
            data-testid="guide-tour-open"
            className="mt-3"
            onClick={() => setTourOpen(true)}
          >
            <Play aria-hidden /> {guide.tour.open}
          </Button>
          <dl className="mt-3 flex flex-col gap-3">
            {guide.tour.areas.map((area) => (
              <div key={area.name}>
                <dt className="text-callout font-semibold">{area.name}</dt>
                <dd className="text-callout text-label">{area.body}</dd>
              </div>
            ))}
          </dl>
        </section>

        <section
          data-testid="guide-faq"
          aria-labelledby="guide-faq-title"
          className="border-t border-hairline pt-6"
        >
          <h2 id="guide-faq-title" className="text-heading">
            {guide.faq.title}
          </h2>
          <div className="mt-3 flex flex-col divide-y divide-hairline">
            {guide.faq.items.map((item) => (
              <details key={item.q} className="py-2">
                <summary className="focus-ring cursor-pointer rounded-sm text-callout font-semibold">
                  {item.q}
                </summary>
                <p className="mt-1 text-callout text-label">{item.a}</p>
              </details>
            ))}
          </div>
        </section>
      </ViewBody>
    </>
  )
}
