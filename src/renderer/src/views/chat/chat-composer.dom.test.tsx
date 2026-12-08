// @vitest-environment jsdom
// 압축 확인 — 요약 대상 개수와 되돌릴 수 없는 이유를 확정 전에 보인다.
import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from 'vitest'
import { act, createRef } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { ChatComposer, ChatAttachMenu } from './chat-composer'
import { ChatBottomMenus } from './chat-bottom-line'
import { FakeResizeObserver } from './fake-resize-observer'
import type { ChatSession } from './use-chat-session'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const roots: Root[] = []

// 메뉴 몸통은 처음 쓸 때 받는다 — 받은 뒤의 입력칸을 본다. Radix 메뉴는 크기 관찰자를 쓴다(jsdom 에는 없다)
const realObserver = (globalThis as { ResizeObserver?: unknown }).ResizeObserver
beforeAll(async () => {
  ;(globalThis as { ResizeObserver?: unknown }).ResizeObserver = FakeResizeObserver
  await Promise.all([ChatAttachMenu.preload(), ChatBottomMenus.preload()])
})
afterAll(() => {
  ;(globalThis as { ResizeObserver?: unknown }).ResizeObserver = realObserver
})

const chat = (messages: ChatSession['messages'], usage: ChatSession['usage'] = null): ChatSession =>
  ({
    messages,
    running: false,
    draft: '',
    usage,
    compacting: false,
    notice: null,
    compact: vi.fn(),
    permissionMode: 'ask',
    setPermissionMode: vi.fn(),
    addImages: vi.fn(),
    notify: vi.fn(),
    setDraft: vi.fn(),
    images: []
  }) as unknown as ChatSession

const assist = {
  chips: null,
  menu: null,
  assistCount: 0,
  trackCaret: () => undefined,
  onKeyDown: () => undefined,
  assistOpen: false,
  assistActiveId: undefined,
  submit: () => undefined
}

const mount = (
  messages: ChatSession['messages'],
  opts: {
    usage?: ChatSession['usage']
    over?: Record<string, unknown>
    onPickFiles?: () => void
  } = {}
): void => {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  act(() => {
    root.render(
      <ChatComposer
        chat={{ ...chat(messages, opts.usage ?? null), ...opts.over }}
        assist={assist as never}
        heavy={false}
        newConversation={() => undefined}
        pastedUrl={null}
        onAddUrl={() => undefined}
        onDismissUrl={() => undefined}
        onPasteUrl={() => undefined}
        clipNote={null}
        onRequestIngest={() => undefined}
        launchOffer={null}
        onLaunch={() => undefined}
        dragOver={false}
        onDragOver={() => undefined}
        onDropPaths={() => undefined}
        onPickFiles={opts.onPickFiles ?? (() => undefined)}
        inputRef={createRef()}
        compactAsk={true}
        onCompactAsk={() => undefined}
      />
    )
  })
}

afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
})

describe('ChatComposer — 압축 미리보기', () => {
  it('요약 대상 개수와 되돌릴 수 없는 이유를 보인다', () => {
    mount([
      { role: 'user', text: '질문 하나' },
      { role: 'assistant', text: '답 하나' },
      { role: 'user', text: '질문 둘' }
    ] as ChatSession['messages'])
    const preview = document.querySelector('[data-testid="chat-compact-preview"]')
    expect(preview).not.toBeNull()
    expect(preview!.textContent).toContain('3개 메시지')
    expect(preview!.textContent).toContain('질문 2')
    expect(preview!.textContent).toContain('되돌릴 수 없는 이유')
  })
})

const byId = (testId: string): HTMLElement | null =>
  document.querySelector<HTMLElement>(`[data-testid="${testId}"]`)

describe('ChatComposer — 압축·사용량은 입력칸 곁이 아니라 맨 아래 고리 카드에 있다', () => {
  it('입력칸 옆에 예전 압축 단추·모델·기억 줄이 없다', () => {
    mount([{ role: 'user', text: '질문' } as ChatSession['messages'][number]], {
      usage: { model: 'claude-opus-4-6', contextPercent: 42 }
    })
    expect(byId('chat-compact-usage')).toBeNull()
    expect(byId('chat-status-bar')).toBeNull()
    // 압축 단추는 카드가 열렸을 때만 있다
    expect(byId('chat-compact')).toBeNull()
  })

  it('입력 상자 밖 맨 아래에 모델·묻는 방식 단추와 연결 줄이 선다', async () => {
    window.api = {
      getEngineSettings: vi.fn(async () => ({ engine: 'claude' })),
      getAccountUsage: vi.fn(async () => null)
    } as unknown as typeof window.api
    mount([])
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0))
    })
    const box = byId('chat-composer')!
    for (const id of ['chat-model', 'chat-mode']) {
      expect(byId(id)).not.toBeNull()
      expect(box.contains(byId(id))).toBe(false)
    }
    expect(byId('chat-engine-line')).not.toBeNull()
  })
})

describe('ChatComposer — 입력칸 아래 줄', () => {
  it('왼쪽 고르기·첨부, 오른쪽 둥근 보내기가 한 줄에 선다', () => {
    mount([])
    const pick = byId('chat-pick')!
    const attach = byId('chat-attach')!
    const ask = byId('chat-ask')!
    const box = byId('chat-composer')!
    for (const el of [pick, attach, ask]) expect(box.contains(el)).toBe(true)
    expect(ask.className).toContain('rounded-full')
    expect(attach.title).toContain('끌어다 놓')
  })

  it('답하는 동안 보내기 자리가 같은 자리 멈춤으로 바뀐다', () => {
    mount([], { over: { running: true } })
    expect(byId('chat-ask')).toBeNull()
    expect(byId('chat-stop')).not.toBeNull()
  })

  it('고르기는 입력칸에 @ 를 넣는다 — 앞에 글이 있으면 띄어쓰기를 먼저 둔다', async () => {
    const setDraft = vi.fn()
    mount([], { over: { draft: '', setDraft } })
    await act(async () => byId('chat-pick')?.click())
    expect(setDraft).toHaveBeenLastCalledWith('@')
    for (const root of roots.splice(0)) act(() => root.unmount())
    document.body.innerHTML = ''
    mount([], { over: { draft: '이 문서', setDraft } })
    // 커서는 글 끝에 있다(jsdom 은 처음 커서를 맨 앞에 둔다)
    ;(byId('chat-input') as HTMLTextAreaElement).setSelectionRange(4, 4)
    await act(async () => byId('chat-pick')?.click())
    expect(setDraft).toHaveBeenLastCalledWith('이 문서 @')
  })

  const openAttach = async (): Promise<void> => {
    const trigger = byId('chat-attach')!
    await act(async () => {
      trigger.focus()
      trigger.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))
    })
  }

  it('첨부 메뉴: 자료로 넣기는 파일 고르기를 부른다', async () => {
    const onPickFiles = vi.fn()
    mount([], { over: {}, onPickFiles })
    await openAttach()
    expect(document.querySelector('[role="menu"]')).not.toBeNull()
    await act(async () => byId('chat-attach-files')?.click())
    expect(onPickFiles).toHaveBeenCalledTimes(1)
  })

  it('첨부 메뉴: 그림 붙이기로 고른 그림은 입력칸 붙여 넣기와 같은 길(addImages)로 간다', async () => {
    const addImages = vi.fn()
    mount([], { over: { addImages } })
    await openAttach()
    const input = byId('chat-attach-images') as HTMLInputElement
    const file = new File(['x'], 'a.png', { type: 'image/png' })
    Object.defineProperty(input, 'files', { configurable: true, value: [file] })
    await act(async () => {
      input.dispatchEvent(new Event('change', { bubbles: true }))
    })
    expect(addImages).toHaveBeenCalledWith([file])
  })

  it('첨부 메뉴: 빠른 명령은 빈 입력칸에 / 를 넣고, 글이 있으면 알린다', async () => {
    const setDraft = vi.fn()
    const notify = vi.fn()
    mount([], { over: { draft: '', setDraft, notify } })
    await openAttach()
    await act(async () => byId('chat-attach-commands')?.click())
    expect(setDraft).toHaveBeenLastCalledWith('/')
    for (const root of roots.splice(0)) act(() => root.unmount())
    document.body.innerHTML = ''
    setDraft.mockClear()
    mount([], { over: { draft: '질문', setDraft, notify } })
    await openAttach()
    await act(async () => byId('chat-attach-commands')?.click())
    expect(setDraft).not.toHaveBeenCalled()
    expect(notify).toHaveBeenCalledTimes(1)
  })
})

describe('ChatComposer — 입력칸 안내', () => {
  const placeholder = (): string | null =>
    document.querySelector('[data-testid="chat-input"]')!.getAttribute('placeholder')

  it('승인 카드를 기다리는 동안은 답하는 중이 아니라 카드를 가리킨다', () => {
    mount([], { over: { running: true, pendingPermission: { tool: 'WebFetch', target: '' } } })
    expect(placeholder()).toBe('위 카드에서 허용이나 거절을 골라 주세요')
  })

  it('답하는 중에는 멈추는 법을 말한다', () => {
    mount([], { over: { running: true } })
    expect(placeholder()).toBe('답하는 중… Enter를 누르면 멈춰요')
  })

  // 칸의 가장 좁은 폭(320)에서 둘째 줄로 넘어가던 안내 — 짧게 둔다
  it('평소 안내는 한 줄에 드는 길이다', () => {
    mount([])
    expect(placeholder()).toBe('질문이나 자료 · @ 문서 붙이기 · / 빠른 명령')
    expect(placeholder()!.length).toBeLessThanOrEqual(28)
  })
})
