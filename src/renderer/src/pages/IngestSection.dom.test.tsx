// @vitest-environment jsdom
// 위키 초안 탭 — 초안 본문·경로 줄은 접힌 자세히로만, 진행 수는 main 이 실어 보낸 수로, 끝나면 결과가 맨 위.
import { afterEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import type { EngineEvent, IngestOutcome } from '../../../shared/ipc-contract'
import { SetupContext } from '../hooks/use-setup'
import type { SetupState } from '../hooks/use-setup-state'
import { useWorkbench } from '../store/workbench'
import { IngestSection } from './IngestSection'
import { applyLanguage } from '../lib/i18n'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const VAULT = '/v'
const roots: Root[] = []
/** 승인 대기 페이지 수 — 위키가 바뀌었다는 알림(`wikiChanged`)이 오면 다시 센다 */
let pendingPages: string[] = []
const wikiListeners: ((rels: string[]) => void)[] = []
const wikiChanged = (): void => wikiListeners.forEach((listener) => listener([]))

const setup = (): SetupState =>
  ({
    vault: 'ok',
    engine: 'ok',
    engineKind: 'claude',
    journey: { clippings: 1, ingested: false, merged: false },
    sync: { ahead: 0, aheadFiles: [], conflicts: [], running: false },
    refresh: vi.fn(),
    refreshJourney: vi.fn(),
    receiveTeamChanges: vi.fn(),
    refreshGithub: vi.fn()
  }) as unknown as SetupState

type Mounted = {
  container: HTMLElement
  emit: (event: EngineEvent) => void
  finish: (outcome: IngestOutcome) => Promise<void>
}

const mount = async (): Promise<Mounted> => {
  let listener: (event: EngineEvent) => void = () => undefined
  let resolve: (outcome: IngestOutcome) => void = () => undefined
  ;(window as unknown as { api: unknown }).api = {
    getVaultStatus: async () => ({ vaultDir: VAULT }),
    onWikiChanged: (next: (rels: string[]) => void) => {
      wikiListeners.push(next)
      return () => wikiListeners.splice(wikiListeners.indexOf(next), 1)
    },
    listReview: async () => ({ pages: pendingPages }),
    listReviewItems: async () => [],
    onIngestEvent: (next: (event: EngineEvent) => void) => {
      listener = next
      return () => undefined
    },
    startIngest: () => new Promise<IngestOutcome>((r) => (resolve = r)),
    cancelIngest: vi.fn()
  }
  useWorkbench.setState({ tree: null })
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  await act(async () => {
    root.render(
      <SetupContext.Provider value={setup()}>
        <IngestSection onOpenReview={vi.fn()} onRunningChange={vi.fn()} />
      </SetupContext.Provider>
    )
  })
  return {
    container,
    emit: (event) => act(() => listener(event)),
    finish: async (outcome) => {
      await act(async () => resolve(outcome))
    }
  }
}

afterEach(() => {
  act(() => applyLanguage('ko'))
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
  delete (window as unknown as { api?: unknown }).api
  pendingPages = []
  useWorkbench.setState(useWorkbench.getInitialState())
})

const byTestId = (container: HTMLElement, id: string): HTMLElement | null =>
  container.querySelector(`[data-testid="${id}"]`)

describe('IngestSection', () => {
  it('언어를 바꾸면 이미 받은 기록 줄도 그 언어로 다시 쓴다', async () => {
    const { container, emit } = await mount()
    act(() => byTestId(container, 'ingest-start')!.click())
    emit({ type: 'done', ok: true } as EngineEvent)
    expect(byTestId(container, 'ingest-events')!.textContent).toBe('작업을 마쳤어요')

    act(() => applyLanguage('en'))

    expect(byTestId(container, 'ingest-events')!.textContent).toBe('Finished the task')
  })

  it('초안 본문·경로 줄은 자세히로만 가고, 진행은 main 이 센 수로 말한다', async () => {
    const { container, emit } = await mount()
    act(() => byTestId(container, 'ingest-start')!.click())
    emit({
      type: 'phase',
      label: '초안 중',
      progress: { done: 0, total: 2, pages: 0, sources: [] }
    })
    emit({ type: 'text', text: '@@ wiki/a.md\n---\ntype: concept\n---\n# 가' })
    emit({ type: 'file-change', path: `${VAULT}/wiki/a.md` })
    emit({
      type: 'phase',
      label: '초안 중',
      progress: { done: 1, total: 2, pages: 1, sources: [] }
    })

    const shown = byTestId(container, 'ingest-events')!
    expect(shown.textContent).toBe('초안 중')
    expect(shown.textContent).not.toContain('@@')
    expect(byTestId(container, 'ingest-raw')!.textContent).toContain('@@ wiki/a.md')
    expect(byTestId(container, 'ingest-raw')!.textContent).toContain('file-change wiki/a.md')
    expect(byTestId(container, 'ingest-summary')!.textContent).toBe(
      '자료 2개 중 1개 초안 마침 · 페이지 초안 1개'
    )
  })

  it('초안 단계 줄의 과정 보기 — 자료 형편과 지금 쓰는 글을 펴고, 글 조각은 자세히 기록에 쌓지 않는다', async () => {
    const { container, emit } = await mount()
    act(() => byTestId(container, 'ingest-start')!.click())
    emit({
      type: 'phase',
      label: 'AI가 초안을 쓰는 중이에요',
      progress: {
        done: 0,
        total: 1,
        pages: 0,
        sources: [{ name: 'a.md', title: '가', state: 'writing', pages: [] }]
      }
    })
    emit({ type: 'text-delta', text: '# 가' })
    emit({ type: 'text-delta', text: ' 나' })

    const toggle = byTestId(container, 'ingest-process-toggle')!
    expect(toggle.getAttribute('aria-expanded')).toBe('false')
    expect(byTestId(container, 'ingest-process')).toBeNull()
    act(() => toggle.click())
    expect(toggle.getAttribute('aria-expanded')).toBe('true')
    expect(byTestId(container, 'ingest-process')!.id).toBe(toggle.getAttribute('aria-controls'))
    expect(byTestId(container, 'ingest-source')!.textContent).toBe('가AI가 쓰는 중')
    expect(byTestId(container, 'ingest-live')!.textContent).toBe('# 가 나')
    expect(byTestId(container, 'ingest-raw')!.textContent).not.toContain('# 가')
  })

  it('지난 단계는 체크와 끝난 말로, 지금 단계만 도는 표시 — 성공으로 끝나면 마지막 단계도 끝난 말', async () => {
    const { container, emit, finish } = await mount()
    act(() => byTestId(container, 'ingest-start')!.click())
    emit({ type: 'phase', label: '팀 변경을 받는 중이에요' })
    emit({ type: 'phase', label: '위키에 정리하는 중이에요' })
    const states = (): string[] =>
      [...container.querySelectorAll('[data-testid="ingest-phase"]')].map(
        (li) => `${li.getAttribute('data-state')}:${li.textContent}`
      )
    expect(states()).toEqual(['done:팀 변경을 받았어요', 'current:위키에 정리하는 중이에요'])

    await finish({ status: 'succeeded', branch: 'app/ingest-2026-10-11' })
    expect(states()).toEqual(['done:팀 변경을 받았어요', 'done:위키에 정리했어요'])
  })

  it('실패로 멈춘 단계는 끝난 말로 바꾸지 않는다', async () => {
    const { container, emit, finish } = await mount()
    act(() => byTestId(container, 'ingest-start')!.click())
    emit({ type: 'phase', label: 'AI가 초안을 쓰는 중이에요' })
    await finish({ status: 'failed', reason: '실패했어요' })
    const li = container.querySelector('[data-testid="ingest-phase"]')!
    expect(li.getAttribute('data-state')).toBe('stopped')
    expect(li.textContent).toBe('AI가 초안을 쓰는 중이에요')
  })

  it('끝 줄은 끝난 단계와 같은 꼴 — 체크와 보조 글', async () => {
    const { container, emit } = await mount()
    act(() => byTestId(container, 'ingest-start')!.click())
    emit({ type: 'done', ok: true } as EngineEvent)
    const done = byTestId(container, 'ingest-done-line')!
    expect(done.querySelector('svg')).not.toBeNull()
    expect(done.className).toContain('text-muted-foreground')
    expect(done.className).not.toContain('font-semibold')
  })

  it('직접 멈춘 것은 실패 색을 쓰지 않는다', async () => {
    const { container, finish } = await mount()
    act(() => byTestId(container, 'ingest-start')!.click())
    await finish({ status: 'canceled', reason: '멈췄어요' })
    const text = byTestId(container, 'ingest-outcome')!.querySelector('p')!
    expect(text.className).not.toContain('text-destructive')
  })

  it('승인 화면이 열려 있으면 "승인으로" 는 보조 단추 — 주 행동이 둘로 보이지 않게', async () => {
    const { container, finish } = await mount()
    act(() => byTestId(container, 'ingest-start')!.click())
    await finish({ status: 'succeeded', branch: 'app/ingest-2026-10-11' })
    expect(byTestId(container, 'ingest-to-review')!.className).toContain('bg-primary')
    act(() => useWorkbench.setState({ view: 'knowledge', knowledgeSection: 'review' }))
    expect(byTestId(container, 'ingest-to-review')!.className).not.toContain('bg-primary')
  })

  it('끝나면 결과 카드가 시작 버튼보다 위에 오고, 시작은 보조 버튼이 된다', async () => {
    const { container, finish } = await mount()
    act(() => byTestId(container, 'ingest-start')!.click())
    await finish({ status: 'succeeded', branch: 'app/ingest-2026-10-11' })

    const outcome = byTestId(container, 'ingest-outcome')!
    const start = byTestId(container, 'ingest-start')!
    expect(outcome.compareDocumentPosition(start) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    expect(start.className).not.toContain('bg-primary')
  })

  it('승인 대기가 생겼다가 모두 승인되면 결과 카드를 내린다 — 승인으로 가라는 말이 남지 않게', async () => {
    pendingPages = ['wiki/a.md']
    const { container, emit, finish } = await mount()
    act(() => byTestId(container, 'ingest-start')!.click())
    emit({ type: 'phase', label: '위키에 정리하는 중이에요' })
    await finish({ status: 'succeeded', branch: 'app/ingest-2026-10-11' })
    await act(async () => wikiChanged())
    expect(byTestId(container, 'ingest-outcome')).not.toBeNull()

    pendingPages = []
    await act(async () => wikiChanged())
    expect(byTestId(container, 'ingest-outcome')).toBeNull()
    // 지난 기록이 남으면 마지막 단계가 "…하는 중이에요" 로 돌아가 다시 도는 것처럼 읽힌다
    expect(byTestId(container, 'ingest-events')).toBeNull()
  })

  it('실패하면 시작 버튼을 숨기고 카드의 다시 시도 하나만 둔다', async () => {
    const { container, finish } = await mount()
    act(() => byTestId(container, 'ingest-start')!.click())
    await finish({ status: 'failed', reason: '실패했어요' })
    expect(byTestId(container, 'ingest-outcome')!.textContent).toContain('다시 시도')
    expect(byTestId(container, 'ingest-start')).toBeNull()
  })

  it('끝나면 결과 카드의 글 영역이 live라 성공·실패를 알린다', async () => {
    const { container, finish } = await mount()
    act(() => byTestId(container, 'ingest-start')!.click())
    await finish({ status: 'succeeded', branch: 'app/ingest-2026-10-11' })
    const live = byTestId(container, 'ingest-outcome')!.querySelector('[role="status"]')!
    expect(live).not.toBeNull()
    expect(live.textContent).toContain('마쳤어요')
    // 실패 경로도 같은 글 영역이라 단추는 밖에 둔다 — 다시 시작해야 새 실행이 된다
    act(() => byTestId(container, 'ingest-start')!.click())
    await finish({ status: 'failed', reason: '실패했어요' })
    const relive = byTestId(container, 'ingest-outcome')!.querySelector('[role="status"]')!
    expect(relive.textContent).toContain('실패했어요')
    expect(relive.querySelector('button')).toBeNull()
  })

  it('멈추기 전송이 실패하면 단추가 돌아오고 이유를 말한다', async () => {
    const { container } = await mount()
    act(() => byTestId(container, 'ingest-start')!.click())
    ;(window as unknown as { api: { cancelIngest: () => Promise<void> } }).api.cancelIngest =
      async () => {
        throw new Error('끊겼어요')
      }
    act(() => byTestId(container, 'ingest-cancel')!.click())
    await act(async () => {
      await Promise.resolve()
    })
    const cancel = byTestId(container, 'ingest-cancel')!
    expect(cancel.textContent).toContain('중지')
    expect(cancel.hasAttribute('disabled')).toBe(false)
    expect(container.querySelector('[role="alert"]')?.textContent).toContain('멈추라는 요청')
    expect(container.querySelector('[role="alert"]')?.textContent).toContain('끊겼어요')
  })
})

describe('IngestSection start guard', () => {
  const countStarts = (): (() => number) => {
    const api = (
      window as unknown as {
        api: { startIngest: (arg?: { skipSync: boolean }) => Promise<IngestOutcome> }
      }
    ).api
    let calls = 0
    const inner = api.startIngest.bind(api)
    api.startIngest = (arg) => {
      calls += 1
      return inner(arg)
    }
    return () => calls
  }

  it('진행 중 외부 시작 요청이 와도 startIngest를 한 번만 부른다', async () => {
    const { container } = await mount()
    const calls = countStarts()
    act(() => byTestId(container, 'ingest-start')!.click())
    expect(calls()).toBe(1)
    act(() => {
      useWorkbench.getState().requestIngest()
    })
    expect(calls()).toBe(1)
  })

  it('같은 틱에 두 번 와도 startIngest를 한 번만 부른다', async () => {
    await mount()
    const calls = countStarts()
    act(() => {
      useWorkbench.getState().requestIngest()
      useWorkbench.getState().requestIngest()
    })
    expect(calls()).toBe(1)
  })
})
