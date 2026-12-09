// @vitest-environment jsdom
// 떠 있는 채팅 머리글 — 좁은 창에서 토글 단추가 pane에 덮여도 머리글 단추로 닫는다.
// 좁은 창으로 열거나 좁아지면 접힌다(문서 가림 방지). 좁은 채로 다시 열면 존중한다.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, StrictMode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { useWorkbench } from '../../store/workbench'
import { useReviewDecisions } from '../../store/review-decisions'
import { ChatPaneHeader } from './chat-pane-header'
import { ChatContext } from './chat-context'
import type { ChatSession } from './use-chat-session'
import { useChatNarrowInit } from './use-chat-narrow-init'
import { chatFloats } from '../../components/layout/shell-fit'
import { applyLanguage } from '../../lib/i18n'
import { readAgentSound, writeAgentSound } from '../../lib/agent-sound-pref'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const roots: Root[] = []
afterEach(() => {
  act(() => applyLanguage('ko'))
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
})

beforeEach(() => {
  useWorkbench.setState({ chatOpen: true, chatTab: 'chat', peek: null })
})

const mount = (node: React.ReactNode): HTMLElement => {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  act(() => root.render(node))
  return container
}

const Probe = ({
  floating = chatFloats(window.innerWidth)
}: {
  floating?: boolean
}): React.JSX.Element => {
  useChatNarrowInit(floating)
  return <></>
}

const setInnerWidth = (width: number): void => {
  Object.defineProperty(window, 'innerWidth', { configurable: true, writable: true, value: width })
}

describe('옆 칸 탭 이름', () => {
  it('승인 초안을 읽는 칸은 참고한 페이지가 아니라 초안 읽기로 부른다', () => {
    useReviewDecisions.setState({
      pages: [{ path: 'wiki/draft.md', slug: 'draft', status: 'added', edited: false }]
    })
    useWorkbench.setState({ chatTab: 'peek', peek: { rel: 'wiki/draft.md', line: null } })
    const container = mount(<ChatPaneHeader floating={false} ingestRunning={false} />)
    // 탭은 아이콘 단추라 이름은 aria-label 에 산다
    expect(container.querySelector('#chat-tab-peek')?.getAttribute('aria-label')).toBe('초안 읽기')
    act(() => useWorkbench.setState({ peek: { rel: 'wiki/a.md', line: null, cited: true } }))
    expect(container.querySelector('#chat-tab-peek')?.getAttribute('aria-label')).toBe(
      '참고한 페이지'
    )
    useReviewDecisions.setState(useReviewDecisions.getInitialState())
  })
})

describe('떠 있는 채팅 머리글', () => {
  it('떠 있을 때 접기 단추가 있고 누르면 채팅 칸이 접힌다', () => {
    const container = mount(<ChatPaneHeader floating ingestRunning={false} />)
    const collapse = container.querySelector('[data-testid="collapse-chat"]')
    expect(collapse).not.toBeNull()
    expect(collapse!.getAttribute('aria-label')).toBe('채팅 칸 접기')
    act(() => (collapse as HTMLElement).click())
    expect(useWorkbench.getState().chatOpen).toBe(false)
  })

  it('자리잡힌 채팅에는 접기 단추가 없다 — 도구 막대의 토글이 맡는다', () => {
    const container = mount(<ChatPaneHeader floating={false} ingestRunning={false} />)
    expect(container.querySelector('[data-testid="collapse-chat"]')).toBeNull()
    // 탭 띠는 그대로 있다
    expect(container.querySelector('[data-testid="chat-tab-chat"]')).not.toBeNull()
    // 웹 조사는 없앤 기능이다
    expect(container.querySelector('[data-testid="chat-tab-research"]')).toBeNull()
  })

  it('탭을 누르면 그 탭으로 열린다', () => {
    const container = mount(<ChatPaneHeader floating ingestRunning={false} />)
    act(() => (container.querySelector('[data-testid="chat-tab-ingest"]') as HTMLElement).click())
    expect(useWorkbench.getState().chatTab).toBe('ingest')
    expect(useWorkbench.getState().chatOpen).toBe(true)
  })

  it('탭은 체계 radius(sm 4px)를 쓴다 — 5px 임의값 밖이다', () => {
    const container = mount(<ChatPaneHeader floating={false} ingestRunning={false} />)
    const tabs = [...container.querySelectorAll('[role="tab"]')]
    expect(tabs.length).toBeGreaterThan(0)
    for (const tab of tabs) {
      expect(tab.classList.contains('rounded-sm')).toBe(true)
      expect(tab.className).not.toContain('rounded-[')
    }
  })
})

describe('열었을 때만 뜨는 탭', () => {
  const tabs = (container: HTMLElement): string[] =>
    [...container.querySelectorAll('[role="tab"]')].map((tab) => tab.id)

  it('참고한 페이지·기록 탭은 열기 전에는 띠에 없다', () => {
    const container = mount(<ChatPaneHeader floating={false} ingestRunning={false} />)
    expect(tabs(container)).toEqual(['chat-tab-chat', 'chat-tab-ingest'])
  })

  it('근거를 열면 참고한 페이지 탭이, 기록을 열면 기록 탭이 생긴다', () => {
    const container = mount(<ChatPaneHeader floating={false} ingestRunning={false} />)
    act(() => useWorkbench.setState({ peek: { rel: 'wiki/a.md', line: null }, chatTab: 'peek' }))
    expect(tabs(container)).toEqual(['chat-tab-chat', 'chat-tab-peek', 'chat-tab-ingest'])
    act(() => useWorkbench.setState({ chatTab: 'history' }))
    expect(tabs(container)).toEqual([
      'chat-tab-chat',
      'chat-tab-peek',
      'chat-tab-ingest',
      'chat-tab-history'
    ])
    act(() => useWorkbench.setState({ peek: null, chatTab: 'chat' }))
    expect(tabs(container)).toEqual(['chat-tab-chat', 'chat-tab-ingest'])
  })

  it('화살표·End 는 보이는 탭 사이만 옮긴다', () => {
    const container = mount(<ChatPaneHeader floating={false} ingestRunning={false} />)
    const list = container.querySelector('[role="tablist"]') as HTMLElement
    const press = (key: string): void => {
      act(() => {
        list.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }))
      })
    }
    press('ArrowRight')
    expect(useWorkbench.getState().chatTab).toBe('ingest')
    press('ArrowRight')
    expect(useWorkbench.getState().chatTab).toBe('chat')
    press('End')
    expect(useWorkbench.getState().chatTab).toBe('ingest')
    press('Home')
    expect(useWorkbench.getState().chatTab).toBe('chat')
    press('ArrowLeft')
    expect(useWorkbench.getState().chatTab).toBe('ingest')
  })

  it('기록 탭이 열린 채 채팅 탭을 누르면 기록 탭이 띠에서 사라진다', () => {
    const container = mount(<ChatPaneHeader floating={false} ingestRunning={false} />)
    act(() => useWorkbench.getState().toggleHistory())
    expect(tabs(container)).toContain('chat-tab-history')
    act(() => (container.querySelector('[data-testid="chat-tab-chat"]') as HTMLElement).click())
    expect(tabs(container)).toEqual(['chat-tab-chat', 'chat-tab-ingest'])
  })

  it('근거를 닫으면 참고한 페이지 탭이 띠에서 사라지고 열기 전 탭으로 돌아간다', () => {
    act(() => useWorkbench.setState({ chatTab: 'ingest' }))
    const container = mount(<ChatPaneHeader floating={false} ingestRunning={false} />)
    act(() => useWorkbench.getState().openPeek('wiki/a.md'))
    expect(tabs(container)).toContain('chat-tab-peek')
    act(() => useWorkbench.getState().closePeek())
    expect(tabs(container)).toEqual(['chat-tab-chat', 'chat-tab-ingest'])
    expect(useWorkbench.getState().chatTab).toBe('ingest')
  })
})

describe('채팅 탭의 답 점', () => {
  const session = (running: boolean): ChatSession => ({ running }) as ChatSession
  const header = (running: boolean): React.ReactNode => (
    <ChatContext.Provider value={session(running)}>
      <ChatPaneHeader floating={false} ingestRunning={false} />
    </ChatContext.Provider>
  )

  it('다른 탭에 있는 동안 답이 오면 점, 다 오면 새 답 점 — 채팅 탭을 열면 걷힌다', () => {
    useWorkbench.setState({ chatTab: 'peek' })
    const container = document.createElement('div')
    document.body.appendChild(container)
    const root = createRoot(container)
    roots.push(root)
    // 점의 풀이는 sr-only 글자로 — 탭 이름(aria-label)은 그대로고 풀이는 설명(aria-describedby)으로 읽힌다
    const chatTab = (): string => container.querySelector('#chat-tab-chat')?.textContent ?? ''
    const name = (): string | null =>
      container.querySelector('#chat-tab-chat')?.getAttribute('aria-label') ?? null

    act(() => root.render(header(true)))
    expect(chatTab()).toContain('답 오는 중')
    act(() => root.render(header(false)))
    expect(chatTab()).toContain('새 답')
    act(() => useWorkbench.setState({ chatTab: 'chat' }))
    expect(chatTab()).toBe('')
    expect(name()).toBe('채팅')
  })

  it('영어에서도 새 답 점은 멈춰 있고 진행 점만 깜빡인다 — 점의 종류를 글자로 가르지 않는다', () => {
    act(() => applyLanguage('en'))
    useWorkbench.setState({ chatTab: 'peek' })
    const container = document.createElement('div')
    document.body.appendChild(container)
    const root = createRoot(container)
    roots.push(root)
    const chatTab = (): HTMLElement => container.querySelector<HTMLElement>('#chat-tab-chat')!
    const dot = (): Element | null => chatTab().querySelector('span[aria-hidden]')

    act(() => root.render(header(true)))
    expect(chatTab().getAttribute('aria-label')).toBe('Chat')
    expect(chatTab().textContent).toBe('Answer coming in')
    expect(dot()?.className).toContain('animate-pulse')
    act(() => root.render(header(false)))
    expect(chatTab().textContent).toBe('New answer')
    expect(dot()?.className).not.toContain('animate-pulse')
  })

  it('채팅 탭을 보고 있으면 점을 달지 않는다', () => {
    mount(header(true))
    expect(document.querySelector('#chat-tab-chat')?.textContent).toBe('')
    expect(document.querySelector('#chat-tab-chat')?.hasAttribute('aria-describedby')).toBe(false)
  })
})

describe('좁은 창 채팅 초기 상태', () => {
  it('좁은 창(764px 미만)으로 열면 채팅 칸은 접힌 채로 시작한다', () => {
    setInnerWidth(700)
    try {
      // StrictMode 이중 마운트에서도 set 한 번으로 끝나야 한다(toggle이면 다시 열린다)
      mount(
        <StrictMode>
          <Probe />
        </StrictMode>
      )
      expect(useWorkbench.getState().chatOpen).toBe(false)
    } finally {
      setInnerWidth(1024)
    }
  })

  it('열린 채로 창이 좁아지면(화면 확대) 접고, 좁은 채로 다시 열면 그대로 둔다', () => {
    const container = document.createElement('div')
    document.body.appendChild(container)
    const root = createRoot(container)
    roots.push(root)
    act(() => root.render(<Probe floating={false} />))
    expect(useWorkbench.getState().chatOpen).toBe(true)
    act(() => root.render(<Probe floating />))
    expect(useWorkbench.getState().chatOpen).toBe(false)
    act(() => useWorkbench.setState({ chatOpen: true }))
    act(() => root.render(<Probe floating />))
    expect(useWorkbench.getState().chatOpen).toBe(true)
  })

  it('좁아져서 접은 칸은 다시 넓어지면 연다 — 사람이 닫은 칸은 그대로 둔다', () => {
    const container = document.createElement('div')
    document.body.appendChild(container)
    const root = createRoot(container)
    roots.push(root)
    act(() => root.render(<Probe floating={false} />))
    act(() => root.render(<Probe floating />))
    expect(useWorkbench.getState().chatOpen).toBe(false)
    act(() => root.render(<Probe floating={false} />))
    expect(useWorkbench.getState().chatOpen).toBe(true)
    // 넓은 창에서 사람이 닫았으면 좁아졌다 넓어져도 닫힌 채
    act(() => useWorkbench.setState({ chatOpen: false }))
    act(() => root.render(<Probe floating />))
    act(() => root.render(<Probe floating={false} />))
    expect(useWorkbench.getState().chatOpen).toBe(false)
    // 좁아져 접힌 뒤 사람이 열었다 닫았으면 그 뜻을 따른다
    act(() => useWorkbench.setState({ chatOpen: true }))
    act(() => root.render(<Probe floating />))
    act(() => useWorkbench.setState({ chatOpen: true }))
    act(() => useWorkbench.setState({ chatOpen: false }))
    act(() => root.render(<Probe floating={false} />))
    expect(useWorkbench.getState().chatOpen).toBe(false)
  })

  it('넓은 창에서는 열린 채로 시작한다', () => {
    setInnerWidth(1280)
    try {
      mount(<Probe />)
      expect(useWorkbench.getState().chatOpen).toBe(true)
    } finally {
      setInnerWidth(1024)
    }
  })
})

describe('머리 아이콘 — 종·새 대화·탭', () => {
  it('탭은 글자 없는 아이콘 단추다 — role=tab · aria-selected · aria-label 이 그대로 있다', () => {
    const container = mount(<ChatPaneHeader floating={false} ingestRunning={false} />)
    const chatTab = container.querySelector('#chat-tab-chat')!
    expect(chatTab.getAttribute('role')).toBe('tab')
    expect(chatTab.getAttribute('data-testid')).toBe('chat-tab-chat')
    expect(chatTab.getAttribute('aria-selected')).toBe('true')
    expect(chatTab.getAttribute('aria-label')).toBe('채팅')
    expect(chatTab.textContent).toBe('')
    expect(chatTab.querySelector('svg')).not.toBeNull()
    expect(container.querySelector('#chat-tab-ingest')?.getAttribute('aria-selected')).toBe('false')
  })

  // 탭 띠를 없앤 뒤에도 위키 초안·기록으로 가는 길이 남아야 한다
  it('위키 초안은 늘, 기록은 열면 아이콘으로 남아 눌러 갈 수 있다', () => {
    const container = mount(<ChatPaneHeader floating={false} ingestRunning={false} />)
    act(() => (container.querySelector('[data-testid="chat-tab-ingest"]') as HTMLElement).click())
    expect(useWorkbench.getState().chatTab).toBe('ingest')
    expect(container.querySelector('#chat-tab-ingest')?.getAttribute('aria-selected')).toBe('true')
    act(() => useWorkbench.getState().toggleHistory())
    const history = container.querySelector('[data-testid="chat-tab-history"]') as HTMLElement
    expect(history.getAttribute('aria-label')).toBe('기록')
    act(() => (container.querySelector('[data-testid="chat-tab-chat"]') as HTMLElement).click())
    expect(useWorkbench.getState().chatTab).toBe('chat')
  })

  it('위키화가 돌면 위키 초안 아이콘에 진행 점이 붙는다', () => {
    const container = mount(<ChatPaneHeader floating={false} ingestRunning />)
    expect(container.querySelector('#chat-tab-ingest span[aria-hidden]')?.className).toContain(
      'animate-pulse'
    )
    expect(container.querySelector('#chat-tab-ingest')?.textContent).toBe('진행 중')
  })

  it('머리 왼쪽 종은 답 끝 소리 대화상자를, 오른쪽 "+" 는 새 대화를 연다', () => {
    const newConversation = vi.fn()
    const session = { running: false, newConversation } as unknown as ChatSession
    const container = mount(
      <ChatContext.Provider value={session}>
        <ChatPaneHeader floating={false} ingestRunning={false} />
      </ChatContext.Provider>
    )
    const bell = container.querySelector('[data-testid="chat-bell"]') as HTMLElement
    // 소리를 켜지 않았으면 꺼짐 — 종 모양이 상태를 말한다
    expect(bell.getAttribute('aria-label')).toBe('답 끝 소리 — 꺼짐')
    const plus = container.querySelector('[data-testid="chat-new"]') as HTMLElement
    expect(plus.getAttribute('aria-label')).toBe('새 대화')
    useWorkbench.setState({ chatTab: 'ingest' })
    act(() => plus.click())
    expect(newConversation).toHaveBeenCalledTimes(1)
    // 새 대화는 채팅 탭으로 돌아온다
    expect(useWorkbench.getState().chatTab).toBe('chat')
  })

  it('세션이 없는 자리에서는 새 대화가 잠긴다', () => {
    const container = mount(<ChatPaneHeader floating={false} ingestRunning={false} />)
    expect(
      (container.querySelector('[data-testid="chat-new"]') as HTMLButtonElement).disabled
    ).toBe(true)
  })
})

describe('머리 종 — 소리 켜짐/꺼짐이 보인다', () => {
  afterEach(() => window.localStorage.clear())

  it('꺼져 있으면 꺼진 종, 켜 두었으면 켜진 종이다 — 이름·툴팁에도 상태가 든다', () => {
    const off = mount(<ChatPaneHeader floating={false} ingestRunning={false} />)
    const bell = off.querySelector('[data-testid="chat-bell"]') as HTMLElement
    expect(bell.getAttribute('data-sound')).toBe('off')
    expect(bell.title).toBe('답 끝 소리 — 꺼짐')
    expect(bell.querySelector('svg')?.getAttribute('class')).toContain('lucide-bell-off')

    writeAgentSound('chirp')
    const on = mount(<ChatPaneHeader floating={false} ingestRunning={false} />)
    const bellOn = on.querySelector('[data-testid="chat-bell"]') as HTMLElement
    expect(bellOn.getAttribute('data-sound')).toBe('on')
    expect(bellOn.getAttribute('aria-label')).toBe('답 끝 소리 — 켜짐')
    expect(bellOn.querySelector('svg')?.getAttribute('class')).not.toContain('bell-off')
  })

  it('대화상자에서 소리를 골라 저장하면 종이 바로 켜진 모양이 된다', async () => {
    const container = mount(<ChatPaneHeader floating={false} ingestRunning={false} />)
    const bell = container.querySelector('[data-testid="chat-bell"]') as HTMLElement
    act(() => bell.click())
    // 대화상자는 처음 열 때 받는다 — 뜰 때까지 기다린다
    const byId = (id: string): HTMLElement | null =>
      document.querySelector<HTMLElement>(`[data-testid="${id}"]`)
    for (let i = 0; i < 100 && byId('agent-sound') === null; i += 1) {
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 20))
      })
    }
    expect(byId('agent-sound')).not.toBeNull()
    await act(async () => byId('agent-sound-pick:chirp')?.click())
    await act(async () => byId('agent-sound-save')?.click())
    expect(bell.getAttribute('data-sound')).toBe('on')
    expect(readAgentSound()).toBe('chirp')
  })
})
