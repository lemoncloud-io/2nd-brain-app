// @vitest-environment jsdom
// 확인 요청 구역 — 목록·열기, 로그인 전이면 기다리지 않고 까닭, 파일이 많으면 앞의 몇 개만 펼친다.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import type { PrFiles, PrReviewFiles, PrReviewList } from '../../../../shared/ipc-contract'
import { messages } from '../../../../shared/i18n'
import { useWorkbench } from '../../store/workbench'
import { PrReviewSection } from './pr-review-section'
import { OPEN_FILES } from './diff-lines'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const ko = messages('ko')
let root: Root
let host: HTMLDivElement
const rows = (kind?: string): HTMLElement[] =>
  Array.from(
    host.querySelectorAll<HTMLElement>(
      kind ? `[data-testid="pr-line"][data-kind="${kind}"]` : '[data-testid="pr-line"]'
    )
  )
const byTestId = (id: string): HTMLElement | null => host.querySelector(`[data-testid="${id}"]`)

const pull = {
  number: 7,
  title: 'Meeting notes',
  author: 'mina',
  head: 'app/edits-1',
  base: 'main',
  url: 'https://github.com/team/vault/pull/7',
  updatedAt: '2026-11-30T10:00:00Z',
  draft: false
}

const files = (n: number): PrFiles => ({
  pull,
  changedFiles: n,
  truncated: false,
  files: Array.from({ length: n }, (_, i) => ({
    path: `wiki/p${i}.md`,
    previousPath: null,
    status: 'modified' as const,
    additions: 1,
    deletions: 0,
    patch: 'shown' as const,
    hunks: [
      { header: '@@ -1 +1 @@', lines: [{ kind: 'add' as const, old: null, new: 1, text: `p${i}` }] }
    ]
  }))
})

const api = {
  listPullRequests: vi.fn<() => Promise<PrReviewList>>(),
  pullRequestFiles: vi.fn<(n: number) => Promise<PrReviewFiles>>()
}
;(window as unknown as { api: typeof api }).api = api

beforeEach(() => {
  useWorkbench.setState(useWorkbench.getInitialState())
  useWorkbench.setState({ view: 'knowledge', knowledgeSection: 'requests' })
  api.listPullRequests
    .mockReset()
    .mockResolvedValue({ ok: true, repo: 'team/vault', pulls: [pull] })
  api.pullRequestFiles.mockReset().mockResolvedValue({ ok: true, files: files(2) })
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})

afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

describe('PrReviewSection', () => {
  // 2026-12-07 UX 리뷰 #18·UI 리뷰 #2 — 머리가 h2 라 화면 제목(h1)이 없었고, 빈 상태가 다른 탭과 다른 꼴이었다
  it('화면 제목은 다른 지식 관리 탭과 같은 h1 이고, 비었으면 같은 빈 상태 꼴이다', async () => {
    api.listPullRequests.mockResolvedValue({ ok: true, repo: 'team/vault', pulls: [] })
    await act(async () => root.render(<PrReviewSection />))
    const h1 = host.querySelector('h1')
    expect(h1?.textContent).toBe(ko.prReview.title)
    expect(h1?.className).toContain('text-title')
    const empty = byTestId('pr-review-empty')!
    expect(empty.querySelector('.text-heading')?.textContent).toBe(ko.prReview.empty)
  })

  it('목록에서 하나를 열면 바뀐 줄이 보이고, 목록으로 돌아간다', async () => {
    await act(async () => root.render(<PrReviewSection />))
    const open = byTestId('pr-review-open-7') as HTMLButtonElement
    expect(open.textContent).toContain('#7 Meeting notes')
    expect(open.textContent).toContain(ko.prReview.byline('mina', 'app/edits-1', 'main'))
    await act(async () => open.click())
    expect(api.pullRequestFiles).toHaveBeenCalledWith(7)
    expect(rows('add').map((r) => r.textContent)).toEqual([
      expect.stringContaining('p0'),
      expect.stringContaining('p1')
    ])
    await act(async () => (byTestId('pr-review-back') as HTMLButtonElement).click())
    expect(byTestId('pr-review-list')).not.toBeNull()
  })

  it('파일을 기다리다 목록으로 돌아가면 늦게 온 답이 다시 끌고 가지 않는다', async () => {
    let late: (reply: PrReviewFiles) => void = () => undefined
    api.pullRequestFiles.mockImplementationOnce(() => new Promise((resolve) => (late = resolve)))
    await act(async () => root.render(<PrReviewSection />))
    await act(async () => (byTestId('pr-review-open-7') as HTMLButtonElement).click())
    await act(async () => (byTestId('pr-review-back') as HTMLButtonElement).click())
    await act(async () => late({ ok: true, files: files(1) }))
    expect(byTestId('pr-review-list')).not.toBeNull()
    expect(byTestId('pr-review-pull')).toBeNull()
  })

  it('로그인 전이면 불러오는 줄 대신 바로 로그인 안내', async () => {
    api.listPullRequests.mockResolvedValue({ ok: false, reason: 'x', needLogin: true })
    await act(async () => root.render(<PrReviewSection />))
    expect(byTestId('pr-review-loading')).toBeNull()
    expect(byTestId('pr-review-refused')?.textContent).toBe(ko.prReview.login)
  })

  it('[ux-1207] 목록을 못 읽으면 원문은 "자세히" 로 접고, 그 줄에서 다시 불러온다', async () => {
    api.listPullRequests.mockRejectedValueOnce(
      new Error('fake backend: pr_review_list is not faked')
    )
    await act(async () => root.render(<PrReviewSection />))
    const error = byTestId('pr-review-error')
    expect(error?.querySelector('p')?.textContent).toBe(ko.prReview.failed)
    expect(error?.querySelector('details')?.textContent).toContain('pr_review_list')
    api.listPullRequests.mockResolvedValueOnce({
      ok: false,
      reason: ko.prReview.notLinked,
      needLogin: false
    })
    await act(async () => byTestId('pr-review-retry')?.click())
    expect(byTestId('pr-review-refused')?.textContent).toBe(ko.prReview.notLinked)
  })

  it('목록을 못 읽어도 멈추지 않고 문장 — 이어지지 않은 보관함은 그 까닭', async () => {
    api.listPullRequests.mockRejectedValueOnce(new Error('boom'))
    await act(async () => root.render(<PrReviewSection />))
    expect(byTestId('pr-review-loading')).toBeNull()
    expect(byTestId('pr-review-error')).not.toBeNull()
    api.listPullRequests.mockResolvedValueOnce({
      ok: false,
      reason: ko.prReview.notLinked,
      needLogin: false
    })
    await act(async () => (byTestId('pr-review-reload') as HTMLButtonElement).click())
    expect(byTestId('pr-review-refused')?.textContent).toBe(ko.prReview.notLinked)
  })

  it(`파일이 많으면 앞의 ${OPEN_FILES}개만 줄을 그린다`, async () => {
    api.pullRequestFiles.mockResolvedValue({ ok: true, files: files(300) })
    await act(async () => root.render(<PrReviewSection />))
    await act(async () => (byTestId('pr-review-open-7') as HTMLButtonElement).click())
    expect(host.querySelectorAll('[data-testid="pr-file"]')).toHaveLength(300)
    expect(rows()).toHaveLength(OPEN_FILES)
  })
})
