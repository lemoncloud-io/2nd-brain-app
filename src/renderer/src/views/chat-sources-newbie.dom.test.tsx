// @vitest-environment jsdom
// 처음 쓰는 사람 테스트(2026-12-07) — 채팅·자료.
// N#7 빈 대화 예시 질문 · N#28 위키 초안 만들러 가기 뒤 안내 · N#17 팀 미동기화 경고 · N#16 보관함 아닌 폴더
import { afterEach, describe, expect, it, vi } from 'vitest'
import { act, createRef } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import type { IngestOutcome } from '../../../shared/ipc-contract'
import { SetupContext } from '../hooks/use-setup'
import type { SetupState } from '../hooks/use-setup-state'
import { useWorkbench } from '../store/workbench'
import type { ChatSession } from './chat/use-chat-session'
import { messages } from '../../../shared/i18n'

vi.mock('../pages/ClipSection', () => ({ ClipSection: () => null }))
vi.mock('../components/waiting-clippings', () => ({ WaitingClippings: () => null }))
vi.mock('../lib/clippings', () => ({ waitingClippings: () => [{ rel: 'Clippings/a.md' }] }))

const { ChatMessageList } = await import('./chat/chat-message-list')
const { SourcesSection } = await import('./sources-section')
const { IngestSection } = await import('../pages/IngestSection')

const ko = messages('ko')

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const roots: Root[] = []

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

const render = async (node: React.ReactNode): Promise<HTMLElement> => {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  await act(async () => {
    root.render(<SetupContext.Provider value={setup()}>{node}</SetupContext.Provider>)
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

const click = async (el: HTMLElement): Promise<void> => {
  await act(async () => {
    el.dispatchEvent(new MouseEvent('click', { bubbles: true }))
  })
}

describe('N#7 빈 대화', () => {
  const list = (chat: Partial<ChatSession>, onEditQuestion = vi.fn()): React.JSX.Element => (
    <ChatMessageList
      chat={{ messages: [], running: false, ...chat } as unknown as ChatSession}
      lastAssistant={-1}
      onEditQuestion={onEditQuestion}
      onOpenFile={vi.fn()}
      vaultFiles={undefined}
      inputRef={createRef()}
      scrollRef={createRef()}
      atBottom
      unread={false}
      onScroll={vi.fn()}
      onScrollToBottom={vi.fn()}
    />
  )

  it('예시 질문을 보이고, 누르면 입력칸에 넣기만 한다 — 보내지 않는다', async () => {
    const onEditQuestion = vi.fn()
    const send = vi.fn()
    const container = await render(list({ send } as Partial<ChatSession>, onEditQuestion))
    const examples = [
      ...container.querySelectorAll<HTMLButtonElement>('[data-testid^="chat-example-"]')
    ]
    expect(examples.map((b) => b.textContent)).toEqual([...ko.chatView.messages.examples])
    expect(examples.length).toBeGreaterThanOrEqual(2)
    expect(byTestId(container, 'chat-examples')!.textContent).toContain(
      ko.chatView.messages.examplesHint
    )
    await click(examples[0])
    expect(onEditQuestion).toHaveBeenCalledWith(ko.chatView.messages.examples[0])
    expect(send).not.toHaveBeenCalled()
  })

  it('대화가 있으면 예시를 내지 않는다', async () => {
    const container = await render(
      list({ messages: [{ role: 'user', text: '안녕' }] } as unknown as Partial<ChatSession>)
    )
    expect(byTestId(container, 'chat-examples')).toBeNull()
  })

  it('입력칸 안내는 @·/ 가 무엇을 하는지 풀어 쓴다', () => {
    expect(ko.chatView.composer.placeholder).not.toContain('(@ 문서, / 명령)')
    expect(ko.chatView.composer.placeholder).toContain('문서 붙이기')
  })
})

describe('N#28 위키 초안 만들러 가기', () => {
  it('누르면 오른쪽 칸이 위키 초안으로 바뀌고, 가운데에도 오른쪽에서 시작하라고 말한다', async () => {
    useWorkbench.setState({ tree: [], chatOpen: false, chatTab: 'chat' })
    const container = await render(<SourcesSection />)
    expect(byTestId(container, 'sources-ingest-hint')).toBeNull()
    await click(byTestId(container, 'sources-open-ingest')!)
    expect(useWorkbench.getState().chatTab).toBe('ingest')
    expect(byTestId(container, 'sources-ingest-hint')!.textContent).toBe(ko.sources.goIngestHint)
    // 오른쪽 칸을 채팅으로 돌리면 안내도 사라진다
    await act(async () => useWorkbench.setState({ chatTab: 'chat' }))
    expect(byTestId(container, 'sources-ingest-hint')).toBeNull()
  })
})

describe('N#17 팀 변경을 못 받은 채 위키 초안 시작', () => {
  it('겹칠 수 있다는 쉬운 말과 함께 다시 받기를 권장(앞·채움)으로, 그대로 시작은 뒤에 둔다', async () => {
    ;(window as unknown as { api: unknown }).api = {
      getVaultStatus: async () => ({ vaultDir: '/v' }),
      onWikiChanged: () => () => undefined,
      listReview: async () => ({ pages: [] }),
      listReviewItems: async () => [],
      onIngestEvent: () => () => undefined,
      startIngest: async (): Promise<IngestOutcome> =>
        ({ status: 'sync-needed', reason: '팀 변경을 받지 못했어요.' }) as IngestOutcome,
      cancelIngest: vi.fn()
    }
    useWorkbench.setState({ tree: null })
    const container = await render(
      <IngestSection onOpenReview={vi.fn()} onRunningChange={vi.fn()} />
    )
    await click(byTestId(container, 'ingest-start')!)
    expect(container.textContent).toContain('겹칠 수 있어요')
    expect(container.textContent).not.toContain('동기화')
    const retry = byTestId(container, 'ingest-retry-sync')!
    const proceed = byTestId(container, 'ingest-proceed-without-sync')!
    expect(retry.compareDocumentPosition(proceed) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    expect(retry.className).toMatch(/(^|\s)bg-primary(\s|$)/)
    expect(proceed.className).not.toMatch(/(^|\s)bg-primary(\s|$)/)
  })
})

describe('N#16 보관함이 아닌 폴더', () => {
  it('첫 말은 "Doki 보관함이 아니에요" 이고 파일 이름은 뒤 괄호로 간다', () => {
    const open = ko.vaultMain.notVault('VAULT_RULES.md·wiki', '/Users/me/Downloads')
    expect(open.startsWith('Doki 보관함이 아니에요')).toBe(true)
    expect(open.indexOf('VAULT_RULES.md')).toBeGreaterThan(open.indexOf('보관함 만들기'))
    const verify = ko.engineMain.notVaultFolder('wiki, raw')
    expect(verify.startsWith('Doki 보관함')).toBe(true)
    expect(verify.indexOf('VAULT_RULES.md')).toBeGreaterThan(verify.indexOf('주세요'))
  })
})
