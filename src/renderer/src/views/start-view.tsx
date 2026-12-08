import { useEffect, useState } from 'react'
import { ArrowRight, Check, CircleHelp } from 'lucide-react'
import { BrandMark } from '../components/brand-mark'
import { EngineConnect } from '../components/start/engine-connect'
import { ENGINE_NAME } from '../lib/install-guide'
import { TeamRepo } from '../components/start/team-repo'
import { VaultCreate } from '../components/start/vault-create'
import { PurposeAsk } from '../components/start/purpose-ask'
import { GithubLogin } from '../components/start/github-login'
import { ErrorNote } from '../components/error-note'
import { FirstSample } from '../components/start/first-sample'
import { useSetup } from '../hooks/use-setup'
import { useViewVisible } from '../components/layout/view-id'
import { ViewBody, ViewHeader } from '../components/layout/view'
import { Button } from '../components/ui/button'
import { startProgress, type StartStepId } from '../lib/start-steps'
import { startDone } from '../lib/start-done'
import { repoLabel, starterSummary, stepPositionText } from '../lib/onboarding-text'
import type { VaultStatus } from '../../../shared/ipc-contract'
import { FIRST_STEPS, firstRunOf, type FirstStepId } from '../lib/first-run'
import { cn } from '../lib/utils'
import { useWorkbench } from '../store/workbench'
import { useT } from '../lib/i18n'
import { LanguagePicker } from '../components/language-picker'
import { OnboardingShell } from './onboarding-shell'
import { toUserError } from '../lib/user-error'

const basename = (path: string): string => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path

const StepMarker = ({
  index,
  state
}: {
  /** null = 번호 없는 원 — 준비 뒤 "나중에 할 것" 은 처음 2걸음과 번호가 겹치지 않게 번호를 달지 않는다 */
  index: number | null
  state: 'done' | 'skipped' | 'current' | 'later'
}): React.JSX.Element => (
  <span
    aria-hidden
    className={cn(
      'flex size-6 shrink-0 items-center justify-center rounded-full text-caption font-semibold tabular-nums',
      state === 'done' && 'bg-foreground text-background',
      state === 'current' && 'border-2 border-foreground text-foreground',
      state === 'later' && 'border border-hairline text-muted-foreground',
      // 건너뛴 단계는 끝낸 일처럼 보이지 않게 — 체크도 번호도 없는 빈 원(2026-12-07 처음 쓰는 사람)
      state === 'skipped' && 'border border-dashed border-muted-foreground'
    )}
  >
    {state === 'done' ? (
      <Check className="size-3.5" strokeWidth={3} />
    ) : state === 'skipped' || index === null ? null : (
      index + 1
    )}
  </span>
)

/**
 * 처음 2걸음 — 준비가 끝난 뒤 첫 승인까지 가는 길. 준비가 끝났을 때만 마운트된다:
 * 구독이 숨은 시작하기에서 돌지 않게(보이면 StartView가 이미 visible 게이트를 탄다).
 * 진행은 저장하지 않고 파생만 한다 — 자료·위키화·승인은 journey(git)에서.
 */
/** 테스트에서 걸음 상태 전이를 직접 마운트한다 — e2e는 첫 상태와 채우기만 본다. */
export const FirstSteps = (): React.JSX.Element => {
  const { journey } = useSetup()
  const openKnowledge = useWorkbench((s) => s.openKnowledge)
  const requestIngest = useWorkbench((s) => s.requestIngest)
  const setView = useWorkbench((s) => s.setView)

  const waiting = journey?.clippings ?? 0
  const first = firstRunOf(journey ?? null)

  const t = useT()
  const firstSteps: Record<
    FirstStepId,
    { title: string; later: string; summary: string; body: React.ReactNode }
  > = {
    clip: {
      title: t.start.first.clip.title,
      later: t.start.first.clip.later,
      summary: t.start.first.clip.summary,
      body:
        waiting > 0 ? (
          <div className="flex flex-col gap-1.5">
            <p className="text-callout text-label">{t.start.first.clip.waiting(waiting)}</p>
            <Button size="sm" data-testid="first-ingest" onClick={requestIngest}>
              {t.start.first.clip.ingest} <ArrowRight aria-hidden />
            </Button>
            <p className="text-caption text-muted-foreground">{t.start.first.clip.ingestHint}</p>
          </div>
        ) : (
          <div className="flex flex-col gap-1.5">
            <Button size="sm" data-testid="first-sources" onClick={() => openKnowledge('sources')}>
              {t.start.first.clip.add} <ArrowRight aria-hidden />
            </Button>
            <FirstSample />
            <p className="text-caption text-muted-foreground">{t.start.first.clip.addHint}</p>
          </div>
        )
    },
    approve: {
      title: t.start.first.approve.title,
      later: t.start.first.approve.later,
      summary: t.start.first.approve.summary,
      body: (
        <div className="flex flex-col gap-1.5">
          <Button size="sm" data-testid="first-review" onClick={() => openKnowledge('review')}>
            {t.start.first.approve.open} <ArrowRight aria-hidden />
          </Button>
        </div>
      )
    }
  }

  return (
    <section
      data-testid="start-first-steps"
      aria-label={t.start.first.label}
      className="flex flex-col gap-3 border-t border-hairline pt-6"
    >
      <div>
        <h2 className="text-callout font-semibold">
          {t.start.first.heading}{' '}
          <span className="font-normal text-muted-foreground">{t.start.first.headingHint}</span>
        </h2>
        <p className="mt-1 text-caption text-muted-foreground">{t.start.first.intro}</p>
      </div>
      {first.complete ? (
        <div className="flex flex-col items-start gap-3">
          <p className="text-callout text-label">{t.start.first.complete}</p>
          {/* 처음 2걸음을 마친 자리 — 매일 쓰는 흐름과 자주 묻는 질문은 사용 안내에 모아 두었다 */}
          <Button
            variant="outline"
            size="sm"
            data-testid="start-guide"
            onClick={() => setView('guide')}
          >
            <CircleHelp aria-hidden /> {t.start.first.guide}
          </Button>
        </div>
      ) : (
        <ol data-testid="start-first-list" className="flex flex-col">
          {FIRST_STEPS.map((id, index) => {
            const step = firstSteps[id]
            const state = first.done[id] ? 'done' : first.current === id ? 'current' : 'later'
            const last = index === FIRST_STEPS.length - 1
            return (
              <li
                key={id}
                data-testid={`start-first-${id}`}
                data-state={first.checking ? 'checking' : state}
                aria-current={state === 'current' ? 'step' : undefined}
                className="flex gap-4"
              >
                <div className="flex flex-col items-center">
                  <StepMarker index={index} state={state} />
                  {!last && <span aria-hidden className="my-1 w-px flex-1 bg-hairline" />}
                </div>
                <div className={cn('min-w-0 flex-1', last ? 'pb-0' : 'pb-6')}>
                  <div className="flex min-h-6 flex-wrap items-baseline gap-x-3">
                    <h3
                      className={cn(
                        'text-callout font-semibold',
                        state === 'later' ? 'text-muted-foreground' : 'text-foreground'
                      )}
                    >
                      {step.title}
                    </h3>
                    <p className="min-w-0 truncate text-caption text-muted-foreground">
                      {state === 'done' ? step.summary : state === 'later' ? step.later : ''}
                    </p>
                  </div>
                  {state === 'current' && <div className="mt-3">{step.body}</div>}
                </div>
              </li>
            )
          })}
        </ol>
      )}
      {first.checking && (
        <p className="text-caption text-muted-foreground" role="status">
          {t.start.first.checking}
        </p>
      )}
    </section>
  )
}

/**
 * 시작하기 — 하루를 시작하는 데 필요한 두 가지(엔진 연결·보관함)를 한 화면에서 순서대로.
 * 지금 할 단계 하나만 펼치고, 끝난 단계는 한 줄 요약이다. 저장하지 않는다 — 준비 상태에서 계산한다.
 * 자료 넣기·위키화·승인은 준비가 아니라 매일 도는 일이라 지식 관리 안에 있다.
 */
export const StartView = (): React.JSX.Element => {
  const t = useT()
  const setup = useSetup()
  const { engine, vault, engineKind, engineStatus, github, remote, remoteKnown, refresh } = setup
  const setView = useWorkbench((s) => s.setView)
  const startFrom = useWorkbench((s) => s.startFrom)
  const setStartFrom = useWorkbench((s) => s.setStartFrom)
  const openSettings = useWorkbench((s) => s.openSettings)
  const startReturn = useWorkbench((s) => s.startReturn)
  const [vaultDir, setVaultDir] = useState<string | null>(null)
  // 첫 실행인지는 마운트할 때 한 번 정한다 — 준비가 끝나 기록이 생겨도 보던 단계가 사라지지 않게
  const [firstRun] = useState(() => !startDone())
  // 첫 질문의 답 — undefined 는 아직 모름, null 은 답 없음. 건너뛰기·나중에 하기는 이번 실행에만 기억한다
  const [purposeAnswer, setPurposeAnswer] = useState<string | null | undefined>(undefined)
  const [purposeSkipped, setPurposeSkipped] = useState(false)
  const [deferredGithub, setDeferredGithub] = useState(false)
  // 끝낸 단계를 머리를 눌러 다시 연 것 — 한 번에 하나
  const [reopened, setReopened] = useState<StartStepId | null>(null)
  const [starter, setStarter] = useState<VaultStatus['starter']>(undefined)
  // 언어는 화면에서 이미 바뀌었다 — 기억에 못 남긴 것만 알린다(문장은 그릴 때 만들어 바꾼 언어로 보인다)
  const [languageError, setLanguageError] = useState<unknown>(null)
  const loggedIn = github?.loggedIn ?? null
  // 못 올린 알림은 아직 원격이 없을 때만 — 아래 GitHub에 올리기에서 다시 올리면 낡은 실패가 남지 않게
  const publishFailed = starter?.publishError !== undefined && remoteKnown && remote === null
  const progress = startProgress({
    purpose: purposeSkipped ? true : purposeAnswer === undefined ? null : purposeAnswer !== null,
    engine,
    github: loggedIn,
    vault,
    // 이번에 GitHub 을 나중에 하기로 했으면 올리기를 바로 다시 내밀지 않는다 — 걸음은 남고 펼치지 않는다
    remote: !remoteKnown ? null : remote !== null ? true : deferredGithub ? null : false,
    deferredGithub,
    startDone: !firstRun
  })
  // 첫 실행이고 준비(AI 연결·보관함)가 안 끝났으면 창 전체 덮개로 한 화면에 질문 하나씩 묻는다(Onlook 레퍼런스, 2026-12-08)
  const onboarding = firstRun && !progress.complete
  // 이번에 펼친 올리기 칸은 올린 뒤에도 접지 않는다 — 연결 성공 줄과 팀원 초대를 같은 칸에서 이어 본다.
  // 보관함마다 따로 — 다른 보관함으로 바꾸면 그 보관함의 상태로 다시 정한다
  const [publishOpenFor, setPublishOpenFor] = useState<string | null>(null)
  if (progress.current === 'publish' && vaultDir !== null && publishOpenFor !== vaultDir)
    setPublishOpenFor(vaultDir)
  const publishOpen = vaultDir !== null && publishOpenFor === vaultDir
  const name = ENGINE_NAME[engineKind]
  // 설정과 같은 연결·볼트 조작을 담는다 — 숨어 있을 때 그리면 같은 버튼이 두 벌 생기고 폴링도 겹친다
  const visible = useViewVisible()

  useEffect(() => {
    window.api
      .getVaultStatus()
      .then((status) => setVaultDir(status.vaultDir))
      .catch(console.error)
  }, [vault])

  useEffect(() => {
    if (!firstRun) return
    window.api
      .getOnboardingPurpose()
      .then(setPurposeAnswer)
      .catch((e: unknown) => {
        // 못 읽으면 다시 묻는다 — 시작하기가 "확인 중" 에 서 있는 것보다 낫다
        console.error('could not read the onboarding purpose', e)
        setPurposeAnswer(null)
      })
  }, [firstRun])

  const steps: Record<
    StartStepId,
    { title: string; later: string; summary: string; body: React.ReactNode }
  > = {
    purpose: {
      title: t.start.purpose.title,
      later: '',
      summary: purposeAnswer
        ? purposeAnswer
        : vault === 'ok'
          ? t.start.purpose.laterVault
          : t.start.purpose.skipped,
      body: (
        <PurposeAsk
          initial={purposeAnswer ?? undefined}
          hideLabel={onboarding}
          onDone={(answer) => {
            // 다시 연 단계의 "나중에 적기" 는 적어 둔 답을 지우지 않고 닫기만 한다
            if (reopened === 'purpose') {
              setReopened(null)
              if (answer === null) return
            }
            setPurposeAnswer(answer)
            if (answer === null) setPurposeSkipped(true)
          }}
        />
      )
    },
    engine: {
      title: t.start.engine.title(name),
      later: t.start.engine.later,
      summary: engineStatus?.auth.email
        ? `${name} · ${engineStatus.auth.email}`
        : t.start.engine.connected(name),
      body: <EngineConnect />
    },
    github: {
      title: t.start.github.title,
      later: t.start.github.later,
      summary:
        loggedIn === true
          ? github?.login
            ? `GitHub · ${github.login}`
            : t.start.github.connected
          : deferredGithub
            ? t.start.github.deferred
            : t.start.github.notYet,
      body: (
        <GithubLogin
          onLater={() => {
            setDeferredGithub(true)
            setReopened(null)
          }}
        />
      )
    },
    vault: {
      title: t.start.vault.title,
      later: t.start.vault.later,
      summary: starter
        ? starterSummary(publishFailed ? starter : { ...starter, publishError: undefined })
        : vaultDir
          ? basename(vaultDir)
          : t.start.vault.ready,
      body: (
        <VaultCreate
          starter={firstRun ? { github: loggedIn === true } : undefined}
          onResult={(status) => {
            if (status.starter) setStarter(status.starter)
            refresh()
          }}
        />
      )
    },
    publish: {
      title: t.start.publish.title,
      later: t.start.publish.later,
      summary: remote ? `GitHub · ${repoLabel(remote.webUrl)}` : '',
      body: <TeamRepo />
    }
  }
  // 다 마치면 본문 제목이 "준비를 마쳤어요" 라 머리 설명은 남은 것(팀 공유 나중에)만 말한다 — 같은 말을 두 번 하지 않는다
  const description = progress.complete
    ? progress.current === 'publish'
      ? t.onboarding.publishLater
      : undefined
    : !firstRun
      ? t.start.descReturning(t.onboarding.publishLater)
      : progress.position !== null
        ? stepPositionText(progress.position, progress.steps.length)
        : t.start.descSteps(progress.steps.length)

  // 다시 열 수 있는 끝난 단계 — 보관함 단계를 다시 열면 두 번째 보관함 만들기가 되고, 답은 보관함이 생기면 방향 문서로 옮겨진다
  const reopenable = (id: StartStepId): boolean =>
    id === 'engine' || id === 'github' || (id === 'purpose' && vault !== 'ok')
  // 끝난 것으로 치지만 사실은 건너뛴 단계 — 체크 대신 빈 원과 "건너뜀"
  const skipped = (id: StartStepId): boolean =>
    (id === 'github' && loggedIn !== true && (deferredGithub || loggedIn === false)) ||
    (id === 'purpose' && !purposeAnswer)
  // 준비를 마친 뒤: 준비 단계와 남은 선택 단계(GitHub에 올리기)를 나눈다
  // 올린 뒤의 올리기 걸음은 끝난 준비로 접는다 — 이 화면에서 방금 올렸으면 성공 줄이 남게 펼친 채로 둔다
  const setupIds = progress.steps.filter(
    (id) => id !== 'publish' || (progress.done.publish && !publishOpen)
  )
  const laterIds = progress.steps.filter((id) => !setupIds.includes(id))

  const stateOf = (id: StartStepId): 'done' | 'skipped' | 'current' | 'later' =>
    progress.done[id]
      ? skipped(id)
        ? 'skipped'
        : 'done'
      : progress.current === id
        ? 'current'
        : 'later'

  const renderStep = (
    id: StartStepId,
    index: number,
    last: boolean,
    numbered: boolean
  ): React.JSX.Element => {
    const step = steps[id]
    const state = stateOf(id)
    const finished = state === 'done' || state === 'skipped'
    const canReopen = finished && reopenable(id)
    const open =
      state === 'current' || (canReopen && reopened === id) || (id === 'publish' && publishOpen)
    return (
      <li
        key={id}
        data-testid={`start-step-${id}`}
        // 건너뜀도 끝난 단계다 — 걸음 판정(done)은 그대로, 모양만 data-skipped 로 가른다
        data-state={progress.checking ? 'checking' : finished ? 'done' : state}
        data-skipped={state === 'skipped' ? 'true' : undefined}
        aria-current={state === 'current' ? 'step' : undefined}
        className="flex gap-4"
      >
        <div className="flex flex-col items-center">
          <StepMarker index={numbered ? index : null} state={state} />
          {!last && <span aria-hidden className="my-1 w-px flex-1 bg-hairline" />}
        </div>
        <div className={cn('min-w-0 flex-1', last ? 'pb-0' : 'pb-6')}>
          <div className="flex min-h-6 flex-wrap items-baseline gap-x-3">
            <h2
              className={cn(
                'text-callout font-semibold',
                state === 'later' ? 'text-muted-foreground' : 'text-foreground'
              )}
            >
              {canReopen ? (
                // 끝낸 단계도 머리를 눌러 다시 열어 고친다(답 고치기·로그인 다시 하기)
                <button
                  type="button"
                  data-testid={`start-step-reopen-${id}`}
                  aria-expanded={reopened === id}
                  onClick={() => setReopened((now) => (now === id ? null : id))}
                  className="focus-ring rounded-sm text-left hover:underline"
                >
                  {step.title}
                </button>
              ) : (
                step.title
              )}
            </h2>
            {state === 'skipped' && (
              <span
                data-testid={`start-step-skipped-${id}`}
                className="text-caption font-medium text-muted-foreground"
              >
                {t.start.skipped}
              </span>
            )}
            {/* 요약에는 사람이 적은 답·저장소 이름처럼 긴 값이 온다 — 잘려도 전체를 툴팁으로 읽는다 */}
            <p
              className="min-w-0 truncate text-caption text-muted-foreground"
              title={finished ? step.summary : undefined}
            >
              {finished ? step.summary : state === 'later' ? step.later : ''}
            </p>
          </div>
          {open && <div className="mt-3">{step.body}</div>}
        </div>
      </li>
    )
  }

  const stepList = (
    ids: readonly StartStepId[],
    testId = 'start-steps',
    numbered = true
  ): React.JSX.Element => (
    <ol data-testid={testId} aria-label={t.start.stepsLabel} className="flex flex-col">
      {ids.map((id, index) => renderStep(id, index, index === ids.length - 1, numbered))}
    </ol>
  )

  if (!visible) return <></>

  if (onboarding) {
    // 덮개에서 보이는 단계 — 뒤로로 다시 연 끝난 단계, 아니면 지금 단계
    const shown = reopened ?? progress.current
    const at = shown === null ? -1 : progress.steps.indexOf(shown)
    const before = at > 0 ? progress.steps[at - 1] : undefined
    const after = at >= 0 ? progress.steps[at + 1] : undefined
    const canOpen = (id: StartStepId | undefined): id is StartStepId =>
      id !== undefined && progress.done[id] && reopenable(id)
    const languageNote = languageError !== null && (
      <ErrorNote
        error={toUserError(languageError, t.common.saveSettingFailed)}
        testId="start-language-error"
      />
    )
    return (
      <OnboardingShell
        header={
          <LanguagePicker
            testIdPrefix="start-language"
            onSaved={() => setLanguageError(null)}
            onSaveFailed={(cause) => setLanguageError(cause)}
          />
        }
        position={at >= 0 ? stepPositionText(at + 1, progress.steps.length) : t.start.checking}
        question={
          shown === null
            ? t.start.checking
            : shown === 'purpose'
              ? t.onboarding.purposeQuestion
              : steps[shown].title
        }
        steps={
          <ol aria-label={t.start.stepsLabel} className="flex items-center gap-1.5">
            {progress.steps.map((id, index) => {
              const state = stateOf(id)
              const finished = state === 'done' || state === 'skipped'
              const summary = finished ? steps[id].summary : ''
              const label = (
                <>
                  <span
                    aria-hidden
                    className={cn(
                      'block h-1 rounded-full transition-[width]',
                      // 지금 보는 단계는 길게 — 끝낸 단계를 다시 열면 그 막대가 길어진다
                      id === shown ? 'w-10' : 'w-6',
                      state === 'done' && 'bg-foreground',
                      state === 'current' && 'bg-foreground/50',
                      // 어두운 화면에서도 남은 단계가 보이게 hairline 보다 한 단 진하게
                      state === 'later' && 'bg-muted-foreground/30',
                      state === 'skipped' && 'border border-dashed border-muted-foreground'
                    )}
                  />
                  <span className="sr-only">
                    {stepPositionText(index + 1, progress.steps.length)} · {steps[id].title}
                    {summary && ` · ${summary}`}
                  </span>
                  {state === 'skipped' && (
                    <span data-testid={`start-step-skipped-${id}`} className="sr-only">
                      {t.start.skipped}
                    </span>
                  )}
                </>
              )
              return (
                <li
                  key={id}
                  data-testid={`start-step-${id}`}
                  // 목록 꼴과 같은 판정 — 건너뜀도 끝난 단계(done), 모양만 data-skipped
                  data-state={progress.checking ? 'checking' : finished ? 'done' : state}
                  data-skipped={state === 'skipped' ? 'true' : undefined}
                  title={summary ? `${steps[id].title} · ${summary}` : steps[id].title}
                  aria-current={id === shown ? 'step' : undefined}
                >
                  {finished && reopenable(id) ? (
                    <button
                      type="button"
                      data-testid={`start-step-reopen-${id}`}
                      onClick={() => setReopened(id)}
                      className="focus-ring flex py-2"
                    >
                      {label}
                    </button>
                  ) : (
                    <span className="flex py-2">{label}</span>
                  )}
                </li>
              )
            })}
          </ol>
        }
        onBack={canOpen(before) ? () => setReopened(before) : undefined}
        onNext={
          reopened === null
            ? undefined
            : () => setReopened(canOpen(after) && after !== progress.current ? after : null)
        }
      >
        <div
          data-testid="onboarding-step"
          data-step={shown ?? undefined}
          className="flex flex-col gap-4"
        >
          {languageNote}
          {shown !== null && steps[shown].body}
        </div>
      </OnboardingShell>
    )
  }

  return (
    <>
      <ViewHeader title={t.start.title} description={description}>
        {/* 설정에서 다시 보기로 왔을 때만 — 처음 온 시작하기에는 돌아갈 설정이 없다 */}
        {startFrom === 'settings' && (
          <Button
            variant="outline"
            size="sm"
            data-testid="back-to-settings"
            onClick={() => {
              setStartFrom(null)
              // 설정은 대화상자다 — 시작하기를 열기 전에 보던 화면으로 돌아오고 그 위에 연다
              setView(startReturn)
              openSettings()
            }}
          >
            {t.start.backToSettings}
          </Button>
        )}
      </ViewHeader>
      <ViewBody width="reading">
        <div data-testid="start-brand" className="flex items-center gap-3">
          <BrandMark size={40} />
          <p className="text-title">Doki</p>
          <LanguagePicker
            testIdPrefix="start-language"
            onSaved={() => setLanguageError(null)}
            onSaveFailed={(cause) => setLanguageError(cause)}
            className="ml-auto"
          />
        </div>
        {languageError !== null && (
          <ErrorNote
            error={toUserError(languageError, t.common.saveSettingFailed)}
            testId="start-language-error"
          />
        )}
        <p className="text-caption text-muted-foreground">{t.start.intro}</p>

        {progress.complete && (
          <section data-testid="start-complete" className="flex flex-col items-start gap-3">
            <h2 className="text-heading">{t.start.doneTitle}</h2>
            <p className="text-callout text-label">{t.start.doneBody}</p>
          </section>
        )}

        {progress.complete && <FirstSteps />}

        {progress.complete ? (
          <>
            {/* 준비를 마치면 처음 2걸음이 지금 할 일이다 — 준비 단계는 접은 한 줄로, 번호가 두 벌로 보이지 않게(2026-12-07) */}
            <details data-testid="start-setup-done" className="border-t border-hairline pt-6">
              <summary className="focus-ring cursor-pointer rounded-sm text-callout font-semibold">
                {t.start.setupDone(setupIds.length)}{' '}
                <span className="font-normal text-muted-foreground">{t.start.setupDoneHint}</span>
              </summary>
              <div className="mt-3">{stepList(setupIds)}</div>
            </details>
            {laterIds.length > 0 && (
              <section
                data-testid="start-later"
                aria-labelledby="start-later-title"
                className="flex flex-col gap-3 border-t border-hairline pt-6"
              >
                <h2 id="start-later-title" className="text-callout font-semibold">
                  {t.start.laterTitle}
                </h2>
                {stepList(laterIds, 'start-later-steps', false)}
              </section>
            )}
          </>
        ) : (
          stepList(progress.steps)
        )}

        {publishFailed && starter?.publishError !== undefined && (
          <ErrorNote
            error={{ text: t.onboarding.starterPublishFailed, detail: starter.publishError }}
            testId="starter-publish-error"
          />
        )}

        {progress.checking && (
          <p className="text-caption text-muted-foreground" role="status">
            {t.start.checking}
          </p>
        )}

        {progress.done.publish && !publishOpen && (
          // 올린 뒤의 팀 저장소 관리(팀원 초대·연결 끊기) — 올리기 전에는 위 걸음이 같은 칸을 펼쳐 둔다
          <details className="border-t border-hairline pt-6">
            <summary
              data-testid="start-team-toggle"
              className="focus-ring cursor-pointer rounded-sm text-callout font-semibold"
            >
              {t.start.teamRepo}{' '}
              <span className="font-normal text-muted-foreground">{t.start.teamRepoHint}</span>
            </summary>
            <div className="mt-3">
              <TeamRepo />
            </div>
          </details>
        )}
      </ViewBody>
    </>
  )
}
