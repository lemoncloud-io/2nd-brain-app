// @vitest-environment jsdom
// 처음 쓰는 사람 테스트(2026-12-07) N#1·#2·#4·#18 — 승인 화면의 말이 실제 동작과 맞는다.
import { afterEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { SetupContext } from '../hooks/use-setup'
import type { SetupState } from '../hooks/use-setup-state'
import { useWorkbench } from '../store/workbench'
import { useReviewDecisions } from '../store/review-decisions'
import { ReviewSection } from './ReviewSection'
import { messages } from '../../../shared/i18n'

const ko = messages('ko')

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const roots: Root[] = []

const setup = (over: Partial<SetupState> = {}): SetupState =>
  ({
    remote: null,
    github: null,
    vault: 'ok',
    engine: 'ok',
    engineKind: 'claude',
    journey: { clippings: 1, ingested: true, merged: false },
    sync: { ahead: 0, aheadFiles: [], conflicts: [], running: false },
    refresh: vi.fn(),
    refreshJourney: vi.fn(),
    receiveTeamChanges: vi.fn(),
    refreshGithub: vi.fn(),
    ...over
  }) as unknown as SetupState

const merged = {
  status: 'merged',
  branch: 'app/ingest-1',
  rejected: [],
  teamReview: null,
  shareError: null,
  published: null,
  publishError: null
}

const mount = async (
  over: Partial<SetupState> = {},
  extraApi: Record<string, unknown> = {}
): Promise<HTMLElement> => {
  ;(window as unknown as { api: unknown }).api = {
    listReview: async () => ({
      branch: 'app/ingest-1',
      defaultBranch: 'main',
      pages: [
        { path: 'wiki/a.md', slug: 'a', status: 'added', edited: false },
        { path: 'wiki/b.md', slug: 'b', status: 'added', edited: false }
      ],
      others: []
    }),
    listReviewItems: async () => [],
    listDismissedReviewItems: async () => [],
    onWikiChanged: () => () => undefined,
    finalizeReview: vi.fn(async () => merged),
    ...extraApi
  }
  useWorkbench.setState({ view: 'knowledge', knowledgeSection: 'review', pages: [] })
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  await act(async () => {
    root.render(
      <SetupContext.Provider value={setup(over)}>
        <ReviewSection />
      </SetupContext.Provider>
    )
  })
  return container
}

afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
  delete (window as unknown as { api?: unknown }).api
  useWorkbench.setState(useWorkbench.getInitialState())
  useReviewDecisions.setState(useReviewDecisions.getInitialState())
})

const byTestId = (container: HTMLElement, id: string): HTMLElement | null =>
  container.querySelector(`[data-testid="${id}"]`)

const click = async (el: HTMLElement): Promise<void> => {
  await act(async () => {
    el.dispatchEvent(new MouseEvent('click', { bubbles: true }))
  })
}

describe('승인 화면 — 처음 쓰는 사람의 말 (N#1·#2·#4·#18)', () => {
  it('N#1 행 단추는 머리의 "위키에 넣기" 와 다른 말이다 — 포함·빼기', async () => {
    const container = await mount()
    expect(byTestId(container, 'review-approve-wiki/a.md')!.textContent).toBe(ko.review.approve)
    expect(byTestId(container, 'review-reject-wiki/a.md')!.textContent).toBe(ko.review.reject)
    expect(ko.review.approve).not.toContain('넣기')
    expect(ko.review.approve).not.toBe('승인')
  })

  it('N#1 하나도 안 읽고 넣기를 누르면 확인창이 안 읽은 페이지 수를 먼저 말한다', async () => {
    const container = await mount()
    await click(byTestId(container, 'review-finalize')!)
    expect(byTestId(container, 'review-confirm-unread')!.textContent).toBe(ko.review.unread(2))
    // 둘 다 읽으면 안 읽은 줄은 없다
    await act(async () => {
      byTestId(container, 'review-confirm-cancel')!.dispatchEvent(
        new MouseEvent('click', { bubbles: true })
      )
    })
    await click(byTestId(container, 'review-open-wiki/a.md')!)
    await click(byTestId(container, 'review-open-wiki/b.md')!)
    await click(byTestId(container, 'review-finalize')!)
    expect(byTestId(container, 'review-confirm-unread')).toBeNull()
  })

  it('N#2 전부 빼면 단추·확인창이 "초안 버리기" 를 말하고 버린 초안이 다시 나오지 않는다고 적는다', async () => {
    const container = await mount()
    await click(byTestId(container, 'review-reject-all')!)
    expect(byTestId(container, 'review-finalize')!.textContent).toBe(ko.review.discard)
    await click(byTestId(container, 'review-finalize')!)
    expect(byTestId(container, 'review-confirm')!.textContent).toContain(
      ko.review.confirmDiscard(2)
    )
    expect(byTestId(container, 'review-confirm-merge')!.textContent).toBe(ko.review.discardConfirm)
    expect(byTestId(container, 'review-confirm-unread')).toBeNull()
  })

  it('N#18 내 GitHub 저장소면 바로 올라가 되돌릴 수 없다는 한 문장만 보인다', async () => {
    const container = await mount({
      remote: { url: 'https://github.com/me/notes.git', webUrl: 'https://github.com/me/notes' },
      github: { loggedIn: true, login: 'Me' } as SetupState['github']
    })
    await click(byTestId(container, 'review-finalize')!)
    expect(byTestId(container, 'review-confirm-team')!.textContent).toBe(ko.review.publishSolo)
  })

  it('N#18 남의(팀) 저장소면 팀 확인 요청으로 간다는 한 문장만 보인다', async () => {
    const container = await mount({
      remote: { url: 'https://github.com/team/notes.git', webUrl: 'https://github.com/team/notes' },
      github: { loggedIn: true, login: 'me' } as SetupState['github']
    })
    await click(byTestId(container, 'review-finalize')!)
    expect(byTestId(container, 'review-confirm-team')!.textContent).toBe(ko.review.publishTeam)
  })

  it('N#4 넣은 뒤 결과 카드가 채팅으로 안내하고, 오른쪽 칸이 위키 초안 탭이면 채팅으로 돌린다', async () => {
    const container = await mount()
    useWorkbench.setState({ chatOpen: true, chatTab: 'ingest' })
    await click(byTestId(container, 'review-finalize')!)
    await click(byTestId(container, 'review-confirm-merge')!)
    expect(byTestId(container, 'review-next-chat')!.textContent).toContain(ko.review.nextChat)
    expect(useWorkbench.getState().chatTab).toBe('chat')
    useWorkbench.setState({ chatTab: 'history', chatFocusAt: 0 })
    await click(byTestId(container, 'review-ask-chat')!)
    expect(useWorkbench.getState().chatTab).toBe('chat')
    expect(useWorkbench.getState().chatFocusAt).toBeGreaterThan(0)
  })
})
