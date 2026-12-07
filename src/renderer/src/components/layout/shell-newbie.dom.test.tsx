// @vitest-environment jsdom
// 처음 쓰는 사람 테스트(2026-12-07) — 셸.
// N#3(UX#9) 사이드바 연결 줄 · N#6 혼자 쓰는 보관함의 받기 줄 · N#22 보관함 전 파일 칸 · N#30 혼자 쓸 때 확인 요청 탭
import { afterEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { SetupContext } from '../../hooks/use-setup'
import type { SetupState } from '../../hooks/use-setup-state'
import { useWorkbench } from '../../store/workbench'
import { messages } from '../../../../shared/i18n'

vi.mock('./sidebar-panes', () => ({ SidebarPanes: () => null }))
vi.mock('./share-line', () => ({ ShareLine: () => null }))
vi.mock('./update-restart', () => ({ UpdateRestart: () => null }))
vi.mock('../../lib/knowledge-badge', async (actual) => ({
  ...(await actual<typeof import('../../lib/knowledge-badge')>()),
  useKnowledgeCounts: () => ({ approvals: 0, items: 0, clippings: 0 })
}))
vi.mock('../../views/sources-section', () => ({ SourcesSection: () => null }))
vi.mock('../../views/search-view', () => ({ SearchView: () => null }))
vi.mock('../../views/graph-view', () => ({ GraphView: () => null }))
vi.mock('../../views/lint-view', () => ({ LintView: () => null }))
vi.mock('../../pages/ReviewSection', () => ({ ReviewSection: () => null }))
vi.mock('../../views/mini-app-section', () => ({ MiniAppSection: () => null }))
vi.mock('../../views/pr-review/pr-review-section', () => ({ PrReviewSection: () => null }))

const { Sidebar } = await import('./sidebar')
const { SyncLine } = await import('./sync-line')
const { FileTree } = await import('../tree/file-tree')
const { KnowledgeView } = await import('../../views/knowledge-view')

const ko = messages('ko')

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const roots: Root[] = []

const sync = {
  ahead: 0,
  aheadFiles: [],
  newDocs: [],
  held: null,
  skipped: null,
  shared: null,
  running: false,
  conflicts: [],
  received: 0,
  behind: 0,
  error: null,
  via: null,
  at: null
}

const setup = (over: Partial<SetupState> = {}): SetupState =>
  ({
    vault: 'ok',
    engine: 'ok',
    engineKind: 'claude',
    engineStatus: null,
    journey: null,
    remote: null,
    remoteKnown: true,
    github: null,
    sync,
    error: null,
    refresh: vi.fn(),
    refreshJourney: vi.fn(),
    receiveTeamChanges: vi.fn(),
    refreshGithub: vi.fn(),
    ...over
  }) as SetupState

const render = async (
  node: React.ReactNode,
  over: Partial<SetupState> = {}
): Promise<HTMLElement> => {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  await act(async () => {
    root.render(<SetupContext.Provider value={setup(over)}>{node}</SetupContext.Provider>)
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

const connected = {
  engine: 'claude',
  cli: { path: '/usr/local/bin/claude', version: '2.0.0' },
  auth: { loggedIn: true, email: 'me@example.com' }
} as unknown as SetupState['engineStatus']

describe('N#3 사이드바 연결 줄', () => {
  it('시작하기가 연결을 확인하면 사이드바도 같은 값을 말한다 — 따로 읽은 낡은 값이 아니라', async () => {
    ;(window as unknown as { api: unknown }).api = {
      getAppInfo: async () => ({ version: '0.0.0' }),
      // 사이드바가 따로 읽던 값 — 시작하기가 연결하기 전 것이라 "설치 안 됨" 이다
      getEngineStatus: async () => ({
        engine: 'claude',
        cli: { missing: true },
        auth: { loggedIn: false }
      }),
      getVaultStatus: async () => ({ vaultDir: null }),
      onWikiChanged: () => () => undefined
    }
    const container = await render(<Sidebar panel={{ width: 240 } as never} shown />, {
      engineStatus: connected,
      vault: 'none'
    })
    const line = byTestId(container, 'sidebar-claude')!.textContent!
    expect(line).not.toContain(ko.shell.engineMissing)
    expect(line).toContain(ko.shell.engineConnected('me@example.com'))
  })
})

describe('N#6 팀 저장소가 없는 보관함', () => {
  it('받은 적 없어도 "팀 변경 받기" 대신 혼자 쓰는 중이라고 말하고 연결은 설정으로 간다', async () => {
    const container = await render(<SyncLine />, { remote: null, remoteKnown: true })
    const line = byTestId(container, 'sidebar-sync-line')!
    expect(line.textContent).toContain(ko.sync.solo)
    expect(line.textContent).not.toContain(ko.sync.never(''))
    expect(line.textContent).toContain(ko.shell.syncConnect)
  })

  it('팀 저장소가 있으면 지금처럼 받기 줄이다', async () => {
    const container = await render(<SyncLine />, {
      remote: { url: 'https://github.com/team/notes.git', webUrl: 'https://github.com/team/notes' }
    })
    expect(byTestId(container, 'sidebar-sync-line')!.textContent).toContain(ko.sync.never(''))
  })
})

describe('N#22 보관함을 만들기 전의 파일 칸', () => {
  it('새 노트·새 폴더 단추를 끄고 보관함을 만들면 문서가 보인다고 말한다', async () => {
    ;(window as unknown as { api: unknown }).api = { onWikiChanged: () => () => undefined }
    const container = await render(<FileTree />, { vault: 'none' })
    expect((byTestId(container, 'tree-new-note') as HTMLButtonElement).disabled).toBe(true)
    expect((byTestId(container, 'tree-new-folder') as HTMLButtonElement).disabled).toBe(true)
    expect(byTestId(container, 'tree-no-vault')!.textContent).toBe(ko.files.noVault)
  })
})

describe('N#30 혼자 쓸 때 지식 관리 탭', () => {
  it('팀 저장소가 없으면 확인 요청 탭을 숨긴다', async () => {
    ;(window as unknown as { api: unknown }).api = { onWikiChanged: () => () => undefined }
    const container = await render(<KnowledgeView />, { remote: null, remoteKnown: true })
    expect(byTestId(container, 'knowledge-tab-requests')).toBeNull()
    expect(byTestId(container, 'knowledge-tab-review')).not.toBeNull()
  })

  it('팀 저장소가 있으면 확인 요청 탭이 있다', async () => {
    ;(window as unknown as { api: unknown }).api = { onWikiChanged: () => () => undefined }
    const container = await render(<KnowledgeView />, {
      remote: { url: 'https://github.com/team/notes.git', webUrl: 'https://github.com/team/notes' }
    })
    expect(byTestId(container, 'knowledge-tab-requests')).not.toBeNull()
  })
})
