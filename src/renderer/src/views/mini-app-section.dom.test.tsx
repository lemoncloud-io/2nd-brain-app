// @vitest-environment jsdom
// 미니앱 구역 — 열 수 있는 앱은 열기, 고장 난 앱은 까닭만(다른 앱은 그대로), 실패 문장, 보관함 전환 때 다시 읽기.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import type { MiniAppEntry } from '../../../shared/ipc-contract'
import { messages } from '../../../shared/i18n'
import { useWorkbench } from '../store/workbench'
import { problemText } from '../lib/mini-app-text'
import { MiniAppSection } from './mini-app-section'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const ko = messages('ko')

const APPS: MiniAppEntry[] = [
  {
    kind: 'broken',
    folder: 'bad',
    problem: { kind: 'unsupported-permission', name: 'vault:write' }
  },
  { kind: 'ready', id: 'hello', title: 'Hello mini app', entry: 'index.html' }
]

let onChanged: (rels: string[]) => void = () => undefined
const api = {
  listMiniApps: vi.fn<() => Promise<MiniAppEntry[]>>(),
  openMiniApp: vi.fn<(id: string) => Promise<void>>(),
  onWikiChanged: vi.fn((listener: (rels: string[]) => void) => {
    onChanged = listener
    return () => undefined
  })
}
;(window as unknown as { api: typeof api }).api = api

let root: Root
let host: HTMLDivElement

const byTestId = (id: string): HTMLElement | null => host.querySelector(`[data-testid="${id}"]`)

beforeEach(() => {
  useWorkbench.setState(useWorkbench.getInitialState())
  useWorkbench.setState({ view: 'knowledge', knowledgeSection: 'apps' })
  api.listMiniApps.mockReset().mockResolvedValue(APPS)
  api.openMiniApp.mockReset().mockResolvedValue(undefined)
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})

afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

describe('MiniAppSection', () => {
  // 2026-12-07 UX 리뷰 #18·UI 리뷰 #2 — 머리가 h2 라 화면 제목(h1)이 없었고, 빈 상태 꼴이 다른 탭과 달랐다
  it('화면 제목은 다른 지식 관리 탭과 같은 h1 이다', async () => {
    await act(async () => root.render(<MiniAppSection />))
    const h1 = host.querySelector('h1')
    expect(h1?.textContent).toBe(ko.miniApp.title)
    expect(h1?.className).toContain('text-title')
    expect(host.querySelector('h2')).toBeNull()
  })

  it('비었으면 다른 탭과 같은 빈 상태 꼴(제목·설명)이다', async () => {
    api.listMiniApps.mockResolvedValue([])
    await act(async () => root.render(<MiniAppSection />))
    const empty = byTestId('mini-app-empty')!
    expect(empty.querySelector('.text-heading')?.textContent).toBe(ko.miniApp.empty)
    expect(empty.textContent).toContain(ko.miniApp.emptyHint)
  })

  it('열 수 있는 앱은 열기, 고장 난 앱은 까닭과 접은 원문 — 한 앱이 틀려도 다른 앱은 열린다', async () => {
    await act(async () => root.render(<MiniAppSection />))
    const button = byTestId('mini-app-open-hello') as HTMLButtonElement
    expect(button.getAttribute('aria-label')).toBe(ko.miniApp.openLabel('Hello mini app'))
    const broken = byTestId('mini-app-broken-bad')?.textContent ?? ''
    expect(broken).toContain(ko.miniApp.problem.unsupportedPermission('vault:write'))
    expect(broken).toContain('vault:write')
    await act(async () => button.click())
    expect(api.openMiniApp).toHaveBeenCalledWith('hello')
    expect(button.disabled).toBe(false)
  })

  it('열기 실패는 문장으로, 보관함을 바꾸면 다시 읽는다', async () => {
    api.openMiniApp.mockRejectedValueOnce(new Error(ko.miniApp.openFailed))
    await act(async () => root.render(<MiniAppSection />))
    await act(async () => (byTestId('mini-app-open-hello') as HTMLButtonElement).click())
    expect(host.querySelector('[role="alert"]')?.textContent).toContain(ko.miniApp.openFailed)
    api.listMiniApps.mockResolvedValueOnce([])
    await act(async () => onChanged([]))
    expect(byTestId('mini-app-empty')?.textContent).toContain(ko.miniApp.empty)
  })

  it('늦게 온 옛 목록이 새 목록을 덮지 않는다', async () => {
    let late: (apps: MiniAppEntry[]) => void = () => undefined
    api.listMiniApps
      .mockReset()
      .mockImplementationOnce(() => new Promise((resolve) => (late = resolve)))
      .mockResolvedValueOnce([])
    await act(async () => root.render(<MiniAppSection />))
    await act(async () => onChanged([]))
    expect(byTestId('mini-app-empty')).not.toBeNull()
    await act(async () => late(APPS))
    expect(byTestId('mini-app-open-hello')).toBeNull()
  })

  it('보이지 않을 때는 읽지 않는다', async () => {
    useWorkbench.setState({ knowledgeSection: 'sources' })
    await act(async () => root.render(<MiniAppSection />))
    expect(api.listMiniApps).not.toHaveBeenCalled()
  })

  it('고장 까닭마다 사전 문장이 있다', () => {
    for (const problem of [
      { kind: 'missing' },
      { kind: 'too-large' },
      { kind: 'not-json', detail: 'x' },
      { kind: 'version' },
      { kind: 'bad-id' },
      { kind: 'id-mismatch', id: 'x' },
      { kind: 'bad-title' },
      { kind: 'bad-entry' },
      { kind: 'entry-missing' },
      { kind: 'no-dist' },
      { kind: 'unsupported-permission', name: 'x' },
      { kind: 'not-inside' }
    ] as const) {
      expect(problemText(problem)).toBeTruthy()
    }
  })
})
