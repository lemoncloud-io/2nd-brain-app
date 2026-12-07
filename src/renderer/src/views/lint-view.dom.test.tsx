// @vitest-environment jsdom
// 점검 탭 — 고치고 돌아오면 목록이 최신이고, 다시 점검이 항상 닿으며, 만든 노트는 알린다.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { useWorkbench } from '../store/workbench'
import { LintView } from './lint-view'
import { messages } from '../../../shared/i18n'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let changed: ((rels: string[]) => void) | null = null
const listeners = new Set<(rels: string[]) => void>()
const api = {
  lintWiki: vi.fn<() => Promise<unknown>>(),
  lintAiPages: vi.fn<() => Promise<number>>().mockResolvedValue(3),
  lintAiRun: vi.fn<() => Promise<unknown>>(),
  onLintAiEvent: (): (() => void) => () => undefined,
  // 검토 항목(AI 점검이 남긴 것)도 점검 탭에 있다
  listReviewItems: vi.fn<() => Promise<unknown[]>>().mockResolvedValue([]),
  listDismissedReviewItems: vi.fn<() => Promise<unknown[]>>().mockResolvedValue([]),
  // 점검 탭 안에서 구조 목록과 검토 항목이 따로 듣는다 — 듣는 쪽 모두에게 보낸다
  onWikiChanged: (listener: (rels: string[]) => void): (() => void) => {
    listeners.add(listener)
    changed = (rels) => listeners.forEach((l) => l(rels))
    return () => {
      listeners.delete(listener)
      if (listeners.size === 0) changed = null
    }
  }
}
;(window as unknown as { api: typeof api }).api = api

const report = { structure: [], verify: { status: 'pass' } }

let root: Root
let host: HTMLDivElement

beforeEach(() => {
  api.lintWiki.mockReset()
  api.lintWiki.mockResolvedValue(report)
  changed = null
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  useWorkbench.setState({ view: 'knowledge', knowledgeSection: 'lint', pages: [] })
})

afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

const byTestId = (id: string): HTMLElement | null => host.querySelector(`[data-testid="${id}"]`)

describe('LintView', () => {
  // 2026-12-07 UX 리뷰 #22 — 하는 일이 다른 두 단추가 둘 다 "다시 점검" 이었다
  it('제목 줄 다시 점검과 AI 점검 다시 하기는 이름이 다르다', async () => {
    await act(async () => root.render(<LintView />))
    const refresh = byTestId('lint-refresh')!
    expect(refresh.textContent).toBe(messages('ko').lintView.refresh)
    expect(messages('ko').lintView.refresh).not.toBe(messages('ko').lintView.ai.again)
  })

  it('목록이 있으면 다시 점검이 항상 닿는다', async () => {
    await act(async () => root.render(<LintView />))
    expect(byTestId('lint-refresh')).not.toBeNull()
    api.lintWiki.mockClear()
    await act(async () => byTestId('lint-refresh')?.click())
    expect(api.lintWiki).toHaveBeenCalledTimes(1)
  })

  it('옆 칸에서 고치고 돌아오면 목록을 다시 받는다 — 한 번에 한 번만', async () => {
    await act(async () => root.render(<LintView />))
    expect(api.lintWiki).toHaveBeenCalledTimes(1)
    await act(async () => changed?.(['wiki/a.md']))
    expect(api.lintWiki).toHaveBeenCalledTimes(2)
  })

  it('보고 있지 않을 때는 바뀌어도 다시 받지 않는다 — 돌아오면 진입 효과가 받는다', async () => {
    await act(async () => root.render(<LintView />))
    expect(api.lintWiki).toHaveBeenCalledTimes(1)
    await act(async () => useWorkbench.setState({ knowledgeSection: 'search' }))
    api.lintWiki.mockClear()
    await act(async () => changed?.(['wiki/a.md']))
    expect(api.lintWiki).not.toHaveBeenCalled()
    // 돌아오면 진입 효과가 처음부터 다시 받는다
    await act(async () => useWorkbench.setState({ knowledgeSection: 'lint' }))
    expect(api.lintWiki).toHaveBeenCalledTimes(1)
  })

  it('필터 뜻은 title이 아니라 읽히는 이름으로 가고, 고르면 설명이 글로 보인다', async () => {
    api.lintWiki.mockResolvedValue({
      structure: [{ kind: 'orphan', rel: 'wiki/a.md' }],
      verify: { status: 'pass' }
    })
    await act(async () => root.render(<LintView />))
    const filters = host.querySelector('[data-testid="lint-filters"]')
    expect(filters?.querySelector('[title]')).toBeNull()
    expect(filters?.textContent).toContain('어디에서도 안 열리는 페이지')
    expect(byTestId('lint-kind-hint')).toBeNull()
    const orphan = [...(filters?.querySelectorAll('button') ?? [])].find((b) =>
      b.textContent?.startsWith('어디에서도')
    )
    await act(async () => orphan?.click())
    expect(byTestId('lint-kind-hint')?.textContent).toContain('찾아 들어가기 어려운')
  })

  it('찾은 것이 없으면 거르는 칩을 숨기고 다시 점검은 제목 줄에 남는다', async () => {
    await act(async () => root.render(<LintView />))
    expect(byTestId('lint-filters')).toBeNull()
    expect(host.querySelector('header [data-testid="lint-refresh"]')).not.toBeNull()
  })

  it('중간 등급 배지는 밝은 면에서 읽히는 primary-ink 글자다', async () => {
    api.lintAiRun.mockResolvedValue({
      status: 'found',
      findings: [
        { severity: 'medium', kind: 'suggestion', title: '제안', rel: 'a.md', detail: '내용' }
      ]
    })
    await act(async () => root.render(<LintView />))
    await act(async () => host.querySelector<HTMLElement>('[data-testid="lint-ai-start"]')?.click())
    await act(async () => host.querySelector<HTMLElement>('[data-testid="lint-ai-go"]')?.click())
    const badge = host.querySelector('[data-testid="lint-severity"]')!
    expect(badge.textContent).toBe('보통')
    expect(badge.classList.contains('text-primary-ink')).toBe(true)
    expect(badge.classList.contains('text-primary')).toBe(false)
  })

  it('[ux-1207] AI 점검이 로그인 같은 까닭으로 끝나면 그 문장을 오류 줄로 보이고 "답을 못 읽었다" 고 하지 않는다', async () => {
    api.lintAiRun.mockRejectedValue(new Error('Claude에 다시 로그인해 주세요'))
    await act(async () => root.render(<LintView />))
    await act(async () => host.querySelector<HTMLElement>('[data-testid="lint-ai-start"]')?.click())
    await act(async () => host.querySelector<HTMLElement>('[data-testid="lint-ai-go"]')?.click())
    expect(byTestId('lint-ai-unparsed')).toBeNull()
    expect(byTestId('lint-ai-error')?.textContent).toContain('Claude에 다시 로그인해 주세요')
    // 다음 할 일 — 점검을 다시 시작할 단추가 그대로 닿는다
    expect(byTestId('lint-ai-start')).not.toBeNull()
  })

  it('구조 목록을 다시 받아도 진행 중인 AI 점검은 죽지 않는다', async () => {
    // 끝나지 않는 실행 — 바뀌는 동안에도 진행 표시가 살아 있어야 한다
    api.lintAiRun.mockReturnValue(new Promise<unknown>(() => {}))
    await act(async () => root.render(<LintView />))
    await act(async () => host.querySelector<HTMLElement>('[data-testid="lint-ai-start"]')?.click())
    await act(async () => host.querySelector<HTMLElement>('[data-testid="lint-ai-go"]')?.click())
    expect(host.querySelector('[data-testid="lint-ai-running"]')).not.toBeNull()
    // 옆에서 저장돼 구조 목록이 다시 와도 AI 칸은 그대로다
    await act(async () => changed?.(['wiki/a.md']))
    await act(async () => Promise.resolve())
    expect(host.querySelector('[data-testid="lint-ai-running"]')).not.toBeNull()
  })
})
