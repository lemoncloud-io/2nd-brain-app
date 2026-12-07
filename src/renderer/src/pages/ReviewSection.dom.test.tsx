// @vitest-environment jsdom
// 승인 — 행마다 승인/거절 버튼이 있고, 체크 해제가 거절이 되지 않는다.
import { afterEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import type { WikiListEntry } from '../../../shared/ipc-contract'
import { SetupContext } from '../hooks/use-setup'
import type { SetupState } from '../hooks/use-setup-state'
import { useWorkbench } from '../store/workbench'
import { useReviewDecisions } from '../store/review-decisions'
import { ReviewSection } from './ReviewSection'
import { messages } from '../../../shared/i18n'

const ko = messages('ko')

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const roots: Root[] = []

const setup = (remote: SetupState['remote'] = null): SetupState =>
  ({
    remote,
    vault: 'ok',
    engine: 'ok',
    engineKind: 'claude',
    journey: { clippings: 1, ingested: true, merged: false },
    sync: { ahead: 0, aheadFiles: [], conflicts: [], running: false },
    refresh: vi.fn(),
    refreshJourney: vi.fn(),
    receiveTeamChanges: vi.fn(),
    refreshGithub: vi.fn()
  }) as unknown as SetupState

const page = (rel: string): WikiListEntry => ({
  rel,
  slug: 'a',
  title: '가 페이지',
  frontmatter: null,
  links: [],
  mtimeMs: 0,
  size: 0
})

const mount = async (
  remote: SetupState['remote'] = null,
  extraApi: Record<string, unknown> = {}
): Promise<HTMLElement> => {
  ;(window as unknown as { api: unknown }).api = {
    listReview: async () => ({
      branch: 'app/ingest-1',
      defaultBranch: 'main',
      pages: [{ path: 'wiki/a.md', slug: 'a', status: 'added', edited: false }],
      others: []
    }),
    listReviewItems: async () => [],
    listDismissedReviewItems: async () => [],
    onWikiChanged: () => () => undefined,
    ...extraApi
  }
  useWorkbench.setState({
    view: 'knowledge',
    knowledgeSection: 'review',
    pages: [page('wiki/a.md')]
  })
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  await act(async () => {
    root.render(
      <SetupContext.Provider value={setup(remote)}>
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
})

const byTestId = (container: HTMLElement, id: string): HTMLElement | null =>
  container.querySelector(`[data-testid="${id}"]`)

const click = (el: HTMLElement): void => {
  act(() => {
    el.dispatchEvent(new MouseEvent('click', { bubbles: true }))
  })
}

describe('ReviewSection', () => {
  it('승인을 기다리는 동안 직접 고친 페이지는 표시하고 거절을 잠근다 — 전체 거절도 그 행은 건너뛴다', async () => {
    const container = await mount(null, {
      listReview: async () => ({
        branch: 'app/ingest-1',
        defaultBranch: 'main',
        pages: [
          { path: 'wiki/a.md', slug: 'a', status: 'added', edited: true },
          { path: 'wiki/b.md', slug: 'b', status: 'added', edited: false }
        ],
        others: []
      })
    })
    expect(byTestId(container, 'review-edited-wiki/a.md')!.textContent).toBe('직접 고침')
    expect(byTestId(container, 'review-edited-wiki/b.md')).toBeNull()
    const locked = byTestId(container, 'review-reject-wiki/a.md') as HTMLButtonElement
    expect(locked.disabled).toBe(true)
    expect(
      document.getElementById(locked.getAttribute('aria-describedby')!)!.textContent
    ).toContain('고친 내용까지 사라져서')
    click(byTestId(container, 'review-reject-all')!)
    expect(byTestId(container, 'review-approve-wiki/a.md')!.getAttribute('aria-pressed')).toBe(
      'true'
    )
    expect(byTestId(container, 'review-reject-wiki/b.md')!.getAttribute('aria-pressed')).toBe(
      'true'
    )
    // 고를 수 있는 것을 다 거절했으면 전체 거절은 꺼진다
    expect((byTestId(container, 'review-reject-all') as HTMLButtonElement).disabled).toBe(true)
  })

  it('넣기 확인은 머리 단추 아래에 떠서 목록을 밀지 않고, 바깥을 누르면 닫힌다', async () => {
    const container = await mount()
    click(byTestId(container, 'review-finalize')!)
    const confirm = byTestId(container, 'review-confirm')!
    expect(container.querySelector('header')!.contains(confirm)).toBe(true)
    expect(confirm.className).toContain('absolute')
    // 되돌릴 수 있다는 말은 결과 카드에만 — 확인과 결과에 두 번 나오지 않는다
    expect(confirm.textContent).not.toContain('되돌릴 수 있어요')
    act(() => {
      byTestId(container, 'review-pages')!.dispatchEvent(
        new PointerEvent('pointerdown', { bubbles: true })
      )
    })
    expect(byTestId(container, 'review-confirm')).toBeNull()
  })

  it('넣은 뒤 옆 칸에 열어 둔 초안 페이지는 닫는다', async () => {
    const container = await mount(null, {
      finalizeReview: async () => ({
        status: 'merged',
        branch: 'app/ingest-1',
        rejected: [],
        teamReview: null,
        shareError: null,
        published: null,
        publishError: null
      })
    })
    click(byTestId(container, 'review-open-wiki/a.md')!)
    expect(useWorkbench.getState().peek?.rel).toBe('wiki/a.md')
    click(byTestId(container, 'review-finalize')!)
    await act(async () => {
      byTestId(container, 'review-confirm-merge')!.dispatchEvent(
        new MouseEvent('click', { bubbles: true })
      )
    })
    expect(byTestId(container, 'review-result')).not.toBeNull()
    expect(useWorkbench.getState().peek).toBeNull()
  })

  it('행의 거절을 누르면 거절이 되고, 승인을 누르면 돌아온다 — 체크박스는 없다', async () => {
    const container = await mount()
    const approve = byTestId(container, 'review-approve-wiki/a.md')!
    const reject = byTestId(container, 'review-reject-wiki/a.md')!
    expect(container.querySelector('input[type="checkbox"]')).toBeNull()
    expect(approve.getAttribute('aria-pressed')).toBe('true')
    click(reject)
    expect(byTestId(container, 'review-approve-wiki/a.md')!.getAttribute('aria-pressed')).toBe(
      'false'
    )
    expect(byTestId(container, 'review-reject-wiki/a.md')!.getAttribute('aria-pressed')).toBe(
      'true'
    )
    click(byTestId(container, 'review-approve-wiki/a.md')!)
    expect(byTestId(container, 'review-approve-wiki/a.md')!.getAttribute('aria-pressed')).toBe(
      'true'
    )
  })

  it('머리에는 새로고침·위키에 넣기만 — 전체 승인·거절은 목록 위 줄에 있다', async () => {
    const container = await mount()
    const header = container.querySelector('header')!
    expect(header.querySelector('[data-testid="review-finalize"]')).not.toBeNull()
    expect(header.querySelector('[data-testid="review-approve-all"]')).toBeNull()
    expect(header.querySelector('[data-testid="review-reject-all"]')).toBeNull()
    // 거절한 것이 없으면 "전체 승인" 단추 대신 지금 상태를 글로 말한다
    expect(byTestId(container, 'review-all-approved')).not.toBeNull()
    click(byTestId(container, 'review-reject-all')!)
    expect(byTestId(container, 'review-approve-all')).not.toBeNull()
  })

  it('행의 고른 단추는 중립 채움 — 주황(primary) 채움은 위키에 넣기 하나뿐이다', async () => {
    const container = await mount()
    expect(byTestId(container, 'review-approve-wiki/a.md')!.className).not.toContain('bg-primary')
    expect(byTestId(container, 'review-approve-wiki/a.md')!.querySelector('svg')).not.toBeNull()
    expect(byTestId(container, 'review-finalize')!.className).toContain('bg-primary')
  })

  it('읽기로 연 페이지를 센다 — 목록 위 줄과 확인 바가 읽어 본 수를 말한다', async () => {
    const container = await mount()
    expect(byTestId(container, 'review-read-count')!.textContent).toBe('읽어 본 0개 / 전체 1개')
    click(byTestId(container, 'review-open-wiki/a.md')!)
    expect(useWorkbench.getState().peek?.rel).toBe('wiki/a.md')
    expect(byTestId(container, 'review-read-count')!.textContent).toBe('읽어 본 1개 / 전체 1개')
    expect(byTestId(container, 'review-open-wiki/a.md')!.textContent).toBe('읽음')
    click(byTestId(container, 'review-finalize')!)
    expect(byTestId(container, 'review-confirm-read')!.textContent).toBe('읽어 본 1개 / 전체 1개')
  })

  it('팀 저장소에 연결돼 있으면 확인 바가 팀 확인 요청과 되돌리면 닫힌다는 것을 말한다', async () => {
    const solo = await mount()
    click(byTestId(solo, 'review-finalize')!)
    expect(byTestId(solo, 'review-confirm-team')).toBeNull()
    for (const root of roots.splice(0)) act(() => root.unmount())
    document.body.innerHTML = ''

    const team = await mount({
      url: 'https://github.com/t/v.git',
      webUrl: 'https://github.com/t/v'
    })
    click(byTestId(team, 'review-finalize')!)
    expect(byTestId(team, 'review-confirm-team')!.textContent).toContain('되돌리면 요청도 닫혀요')
  })

  it('넣은 뒤 결과 카드에 위키에서 보기(첫 페이지)와 되돌릴 수 있는 기한이 있다', async () => {
    const openFile = vi.fn()
    const container = await mount(null, {
      finalizeReview: async () => ({
        status: 'merged',
        branch: 'app/ingest-1',
        rejected: [],
        teamReview: null,
        shareError: null,
        published: null,
        publishError: null
      })
    })
    useWorkbench.setState({ openFile })
    click(byTestId(container, 'review-finalize')!)
    await act(async () => {
      byTestId(container, 'review-confirm-merge')!.dispatchEvent(
        new MouseEvent('click', { bubbles: true })
      )
    })
    expect(byTestId(container, 'review-undo-window')!.textContent).toContain('되돌릴 수 있어요')
    // 성공은 색이 아니라 live로 — 결과 카드는 본문만 live 영역이다(단추 이름까지 읽지 않게)
    expect(byTestId(container, 'review-result')!.querySelector('[role="status"]')).not.toBeNull()
    expect(
      byTestId(container, 'review-result')!
        .querySelector('[role="status"]')!
        .contains(byTestId(container, 'review-undo'))
    ).toBe(false)
    click(byTestId(container, 'review-open-wiki')!)
    expect(openFile).toHaveBeenCalledWith('wiki/a.md')
  })

  it('승인을 연 채로 새 위키 초안이 생기면 목록을 다시 읽고 지난 검사 결과를 내린다', async () => {
    let branch = 'app/ingest-1'
    const listeners: (() => void)[] = []
    const container = await mount(null, {
      listReview: async () => ({
        branch,
        defaultBranch: 'main',
        pages: [
          {
            path: branch === 'app/ingest-1' ? 'wiki/a.md' : 'wiki/b.md',
            slug: 'a',
            status: 'added'
          }
        ],
        others: []
      }),
      onWikiChanged: (next: () => void) => {
        listeners.push(next)
        return () => undefined
      },
      finalizeReview: async () => ({ status: 'verify-failed', defects: ['run-log 가 없어요'] })
    })
    click(byTestId(container, 'review-finalize')!)
    await act(async () => {
      byTestId(container, 'review-confirm-merge')!.dispatchEvent(
        new MouseEvent('click', { bubbles: true })
      )
    })
    expect(byTestId(container, 'review-defects')).not.toBeNull()

    branch = 'app/ingest-2'
    await act(async () => listeners.forEach((next) => next()))
    expect(byTestId(container, 'review-row-wiki/b.md')).not.toBeNull()
    expect(byTestId(container, 'review-defects')).toBeNull()
  })

  it('넣기에 실패하면 이유를 live로 말한다 — detail 없는 plain 분기', async () => {
    const container = await mount(null, {
      finalizeReview: async () => ({ status: 'failed', reason: '다른 창에서 고치는 중이에요' })
    })
    click(byTestId(container, 'review-finalize')!)
    await act(async () => {
      byTestId(container, 'review-confirm-merge')!.dispatchEvent(
        new MouseEvent('click', { bubbles: true })
      )
    })
    const result = byTestId(container, 'review-result')!
    expect(result.textContent).toContain('위키에 넣지 못했어요 — 다른 창에서 고치는 중이에요')
    expect(result.getAttribute('role')).toBe('status')
  })

  it('긴 사유도 "자세히" 로 접지 않는다 — 다음에 할 일이 그 문장에 있다', async () => {
    const reason = ko.reviewMain.editedReject('alpha')
    const container = await mount(null, {
      finalizeReview: async () => ({ status: 'failed', reason })
    })
    click(byTestId(container, 'review-finalize')!)
    await act(async () => {
      byTestId(container, 'review-confirm-merge')!.dispatchEvent(
        new MouseEvent('click', { bubbles: true })
      )
    })
    expect(byTestId(container, 'review-result')!.textContent).toContain(
      `위키에 넣지 못했어요 — ${reason}`
    )
    expect(container.querySelector('details')).toBeNull()
  })

  const finalizeWith = async (
    extra: Record<string, unknown>,
    api: Record<string, unknown> = {}
  ): Promise<HTMLElement> => {
    const container = await mount(
      {
        url: 'https://github.com/alice/2nd-brain.git',
        webUrl: 'https://github.com/alice/2nd-brain'
      },
      {
        finalizeReview: async () => ({
          status: 'merged',
          branch: 'app/ingest-1',
          rejected: [],
          teamReview: null,
          shareError: null,
          published: null,
          publishError: null,
          ...extra
        }),
        ...api
      }
    )
    click(byTestId(container, 'review-finalize')!)
    await act(async () => {
      byTestId(container, 'review-confirm-merge')!.dispatchEvent(
        new MouseEvent('click', { bubbles: true })
      )
    })
    return container
  }

  it('혼자 쓰는 저장소에 올렸으면 GitHub에 올렸다고 하고 GitHub에서 보기를 연다', async () => {
    const openExternal = vi.fn().mockResolvedValue(undefined)
    const container = await finalizeWith(
      { published: 'https://github.com/alice/2nd-brain' },
      { openExternal }
    )
    expect(byTestId(container, 'review-published')!.textContent).toContain('되돌릴 수 없어요')
    click(byTestId(container, 'review-published-open')!)
    expect(openExternal).toHaveBeenCalledWith('https://github.com/alice/2nd-brain')
    // 올라간 넣기는 되돌리지 못한다(review-service undoMerge) — 되돌리기를 내밀지 않는다
    expect(byTestId(container, 'review-undo')).toBeNull()
    expect(byTestId(container, 'review-undo-window')).toBeNull()
  })

  it('올리지 못했으면 무엇이 안 됐는지와 다시 올리기 — 다시 올리면 올렸다고 바뀐다', async () => {
    const pushRemote = vi.fn().mockResolvedValue({ ok: true })
    const container = await finalizeWith(
      { publishError: 'GitHub에 연결하지 못했어요' },
      { pushRemote }
    )
    expect(byTestId(container, 'review-publish-error')!.textContent).toContain(
      'GitHub에는 아직 올리지 못했어요'
    )
    await act(async () => {
      byTestId(container, 'review-republish')!.dispatchEvent(
        new MouseEvent('click', { bubbles: true })
      )
    })
    expect(pushRemote).toHaveBeenCalled()
    expect(byTestId(container, 'review-published')!.textContent).toContain('GitHub에 올렸어요')
    expect(byTestId(container, 'review-republish')).toBeNull()
    expect(document.activeElement).toBe(byTestId(container, 'review-published-open'))
  })

  it('되돌리지 못하면 사유와 다음 할 일이 접히지 않고 보인다', async () => {
    const container = await mount(null, {
      finalizeReview: async () => ({
        status: 'merged',
        branch: 'app/ingest-1',
        rejected: [],
        teamReview: null,
        shareError: null,
        published: null,
        publishError: null
      }),
      undoMerge: async () => ({
        status: 'failed',
        reason: '넣은 뒤 다른 편집이 있어요. 기록에서 하나씩 되돌려 주세요'
      })
    })
    click(byTestId(container, 'review-finalize')!)
    await act(async () => byTestId(container, 'review-confirm-merge')!.click())
    await act(async () => byTestId(container, 'review-undo')!.click())
    const text = '되돌리지 못했어요 — 넣은 뒤 다른 편집이 있어요. 기록에서 하나씩 되돌려 주세요'
    expect(container.textContent).toContain(text)
    const folded = [...container.querySelectorAll('details')].map((d) => d.textContent)
    expect(folded.some((d) => d?.includes('기록에서 하나씩'))).toBe(false)
  })

  it('[ux-1207] 되돌리기가 알 수 없는 까닭으로 실패하면 원문을 접고 그 줄에 다시 되돌리기를 낸다', async () => {
    const undoMerge = vi
      .fn(async () => ({ status: 'undone' }))
      .mockRejectedValueOnce(new Error('fake backend: reviewUndoMerge is not faked'))
    const container = await mount(null, {
      finalizeReview: async () => ({
        status: 'merged',
        branch: 'app/ingest-1',
        rejected: [],
        teamReview: null,
        shareError: null,
        published: null,
        publishError: null
      }),
      undoMerge
    })
    click(byTestId(container, 'review-finalize')!)
    await act(async () => byTestId(container, 'review-confirm-merge')!.click())
    await act(async () => byTestId(container, 'review-undo')!.click())
    // 결과 카드도 같은 testid 를 쓴다 — 오류 줄은 alert 쪽
    const result = container.querySelector('[data-testid="review-result"][role="alert"]')!
    expect(result.querySelector('p')?.textContent).toBe('되돌리지 못했어요')
    expect(result.querySelector('details')?.textContent).toContain('reviewUndoMerge')
    await act(async () => byTestId(container, 'review-undo-again')!.click())
    expect(undoMerge).toHaveBeenCalledTimes(2)
  })

  it('옆 칸에서 고른 결정이 목록에도 보이고, 초안이 사라지면 옆 칸의 목록도 빈다', async () => {
    const container = await mount()
    expect(useReviewDecisions.getState().pages.map((p) => p.path)).toEqual(['wiki/a.md'])
    act(() => useReviewDecisions.getState().decide('wiki/a.md', false))
    expect(byTestId(container, 'review-reject-wiki/a.md')!.getAttribute('aria-pressed')).toBe(
      'true'
    )
    act(() => roots.splice(0).forEach((root) => root.unmount()))
    expect(useReviewDecisions.getState().pages).toEqual([])
    expect(useReviewDecisions.getState().rejected.size).toBe(0)
  })

  it('넣는 동안 옆 칸의 고르기도 잠기고, 끝나면 풀린다', async () => {
    let finish = (): void => undefined
    const container = await mount(null, {
      finalizeReview: () =>
        new Promise((resolve) => {
          finish = () => resolve({ status: 'failed', reason: '저장 공간이 부족해요' })
        })
    })
    click(byTestId(container, 'review-finalize')!)
    await act(async () => byTestId(container, 'review-confirm-merge')!.click())
    expect(useReviewDecisions.getState().busy).toBe(true)
    await act(async () => finish())
    expect(useReviewDecisions.getState().busy).toBe(false)
  })

  it('새 위키 초안의 같은 이름 페이지는 지난 초안의 거절을 물려받지 않는다', async () => {
    let branch = 'app/ingest-1'
    const container = await mount(null, {
      listReview: async () => ({
        branch,
        defaultBranch: 'main',
        pages: [{ path: 'wiki/a.md', slug: 'a', status: 'added', edited: false }],
        others: []
      })
    })
    act(() => useReviewDecisions.getState().decide('wiki/a.md', false))
    await act(async () => byTestId(container, 'review-load')!.click())
    expect(useReviewDecisions.getState().rejected.has('wiki/a.md')).toBe(true)
    branch = 'app/ingest-2'
    await act(async () => byTestId(container, 'review-load')!.click())
    expect(useReviewDecisions.getState().rejected.size).toBe(0)
  })
})
