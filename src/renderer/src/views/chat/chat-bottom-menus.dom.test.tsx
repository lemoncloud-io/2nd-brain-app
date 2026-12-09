// @vitest-environment jsdom
// 채팅 맨 아래 줄 — 모델 메뉴·묻는 방식 메뉴·사용량 고리(올리면 카드). 새 IPC 없이 지금 있는 것만 쓴다.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { EMPTY_ACCOUNT_USAGE, type AccountUsage } from '../../../../shared/account-usage'
import type { EngineSettings } from '../../../../shared/engine-settings'
import { SetupContext } from '../../hooks/use-setup'
import { announceEngineSettings } from '../../lib/engine-settings-sync'
import { useWorkbench } from '../../store/workbench'
import { ChatBottomMenus } from './chat-bottom-menus'
import type { ChatSession } from './use-chat-session'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const roots: Root[] = []

const account = (over: Partial<AccountUsage> = {}): AccountUsage => ({
  ...EMPTY_ACCOUNT_USAGE,
  fiveHour: 45,
  sevenDay: 69,
  ...over
})

type Api = Record<string, unknown>
const useApi = (over: Api = {}): Api => {
  const api: Api = {
    getAccountUsage: vi.fn(async () => account()),
    getEngineSettings: vi.fn(async (): Promise<EngineSettings> => ({ engine: 'claude' })),
    setEngineSettings: vi.fn(async (s: EngineSettings) => s),
    listEngineModels: vi.fn(async () => ['zai/glm-5.3']),
    setChatDefaults: vi.fn(async (d: unknown) => d),
    ...over
  }
  window.api = api as unknown as typeof window.api
  return api
}

const session = (over: Partial<ChatSession> = {}): ChatSession =>
  ({
    usage: null,
    messages: [],
    running: false,
    compacting: false,
    permissionMode: 'ask',
    setPermissionMode: vi.fn(),
    ...over
  }) as unknown as ChatSession

const mount = async (
  chat: ChatSession,
  { engineKind = 'claude', onCompactAsk = vi.fn() } = {}
): Promise<ReturnType<typeof vi.fn>> => {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  await act(async () =>
    root.render(
      <SetupContext.Provider value={{ engineKind } as never}>
        <ChatBottomMenus chat={chat} onCompactAsk={onCompactAsk} />
      </SetupContext.Provider>
    )
  )
  // 약속 사슬(설정 읽기·사용량 읽기)이 다 돈 뒤
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0))
  })
  return onCompactAsk
}

const byId = (testId: string): HTMLElement | null =>
  document.querySelector<HTMLElement>(`[data-testid="${testId}"]`)

const openByKey = async (testId: string): Promise<void> => {
  const trigger = byId(testId)!
  await act(async () => {
    trigger.focus()
    trigger.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))
  })
}

beforeEach(() => {
  useApi()
  useWorkbench.setState({ view: 'doc' })
})

afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
})

describe('사용량 고리', () => {
  it('보일 값이 하나도 없으면 고리를 그리지 않는다 — 0% 로 그려 꽉 찬 것처럼 오해하게 두지 않는다', async () => {
    useApi({ getAccountUsage: vi.fn(async () => EMPTY_ACCOUNT_USAGE) })
    await mount(session())
    expect(byId('chat-context-ring')).toBeNull()
  })

  it('대화가 찬 정도를 알면 고리가 그 퍼센트를 읽어 준다', async () => {
    await mount(session({ usage: { model: 'claude-opus-5', contextPercent: 42 } }))
    const ring = byId('chat-context-ring')
    expect(ring?.getAttribute('aria-label')).toBe('대화가 42% 찼어요')
    expect(ring?.getAttribute('data-percent')).toBe('42')
    // 고리 안 호는 퍼센트만큼만 그려진다 — 둘째 원(호)이 있다
    expect(ring?.querySelectorAll('circle')).toHaveLength(2)
  })

  it('찬 정도를 모르면 빈 원만 — 퍼센트도 호도 지어내지 않는다', async () => {
    await mount(session()) // 값은 계정 사용량뿐(getAccountUsage 기본 응답)
    const ring = byId('chat-context-ring')
    expect(ring).not.toBeNull()
    expect(ring?.getAttribute('data-percent')).toBeNull()
    expect(ring?.getAttribute('aria-label')).toBe('대화 사용량 보기')
    expect(ring?.querySelectorAll('circle')).toHaveLength(1)
  })

  it('초점을 받으면 카드가 뜬다 — 찬 정도·계정 사용량·다시 읽기·대화 줄이기', async () => {
    await mount(
      session({
        usage: { model: 'claude-opus-5', contextPercent: 42 },
        messages: [{ role: 'user', text: '질문' }] as ChatSession['messages']
      })
    )
    expect(byId('chat-context-card')).toBeNull()
    await act(async () => byId('chat-context-ring')?.focus())
    const card = byId('chat-context-card')
    expect(card?.textContent).toContain('기억 42%')
    // 약어(5h·7d)가 아니라 풀어 쓴 문장 — 사전에서 온다
    expect(card?.textContent).toContain('5시간 한도 45%')
    expect(card?.textContent).toContain('이번 주 한도 69%')
    expect(card?.textContent).not.toContain('5h')
    expect(byId('account-usage-reread')).not.toBeNull()
    expect((byId('chat-compact') as HTMLButtonElement).disabled).toBe(false)
  })

  it('다시 읽기는 main 의 기억을 건너뛰고 새로 묻는다', async () => {
    const api = useApi()
    await mount(session({ usage: { model: 'claude-opus-5', contextPercent: 42 } }))
    await act(async () => byId('chat-context-ring')?.focus())
    expect(api.getAccountUsage).toHaveBeenLastCalledWith(false)
    await act(async () => byId('account-usage-reread')?.click())
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0))
    })
    expect(api.getAccountUsage).toHaveBeenLastCalledWith(true)
  })

  it('대화 줄이기는 확인을 묻는 쪽으로 넘긴다 — 누른 즉시 줄이지 않는다', async () => {
    const compact = vi.fn()
    const onCompactAsk = await mount(
      session({
        compact,
        usage: { model: 'claude-opus-5', contextPercent: 42 },
        messages: [{ role: 'user', text: '질문' }] as ChatSession['messages']
      })
    )
    await act(async () => byId('chat-context-ring')?.focus())
    await act(async () => byId('chat-compact')?.click())
    expect(onCompactAsk).toHaveBeenCalledWith(true)
    expect(compact).not.toHaveBeenCalled()
  })

  it('답하는 중이거나 줄일 대화가 없으면 대화 줄이기를 잠근다', async () => {
    await mount(session({ usage: { model: 'claude-opus-5', contextPercent: 42 } }))
    await act(async () => byId('chat-context-ring')?.focus())
    expect((byId('chat-compact') as HTMLButtonElement).disabled).toBe(true)
  })

  // codex 대화에 claude 계정의 한도를 그리면 남의 숫자를 자기 것으로 읽는다
  it('claude 가 아닌 엔진에는 계정 사용량을 묻지도 그리지도 않는다', async () => {
    const api = useApi({ getEngineSettings: vi.fn(async () => ({ engine: 'codex' })) })
    await mount(session({ usage: { model: null, contextPercent: 12 } }), { engineKind: 'codex' })
    expect(api.getAccountUsage).not.toHaveBeenCalled()
    await act(async () => byId('chat-context-ring')?.focus())
    expect(byId('account-usage-reread')).toBeNull()
    expect(byId('chat-context-card')?.textContent).toContain('기억 12%')
  })

  // 채팅 칸은 마운트를 유지한다 — 안 비우면 앞 대화에서 받은 남의 한도가 그대로 남는다
  it('claude 대화에서 받은 여유는 codex 대화로 넘어가면 사라진다', async () => {
    useApi()
    const chat = session({ usage: { model: 'claude-opus-5', contextPercent: 31 } })
    const container = document.createElement('div')
    document.body.appendChild(container)
    const root = createRoot(container)
    roots.push(root)
    const draw = (engineKind: 'claude' | 'codex'): Promise<void> =>
      act(async () =>
        root.render(
          <SetupContext.Provider value={{ engineKind } as never}>
            <ChatBottomMenus chat={chat} onCompactAsk={vi.fn()} />
          </SetupContext.Provider>
        )
      )
    await draw('claude')
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0))
    })
    await act(async () => byId('chat-context-ring')?.focus())
    expect(byId('chat-context-card')?.textContent).toContain('이번 주 한도 69%')
    expect(byId('account-usage-reread')).not.toBeNull()

    await draw('codex')
    expect(byId('chat-context-card')?.textContent).not.toContain('이번 주 한도')
    expect(byId('account-usage-reread')).toBeNull()
  })

  it('다시 채워지기까지 남은 시간은 문장으로 붙는다', async () => {
    useApi({
      getAccountUsage: vi.fn(async () =>
        account({
          fiveHour: 45,
          sevenDay: null,
          fiveHourResetsAt: new Date(Date.now() + 90 * 60_000).toISOString()
        })
      )
    })
    await mount(session({ usage: { model: 'claude-opus-5', contextPercent: 31 } }))
    await act(async () => byId('chat-context-ring')?.focus())
    const text = byId('chat-context-card')?.textContent ?? ''
    expect(text).toContain('5시간 한도 45%')
    expect(text).toContain('1h 30m 뒤 다시 채워짐')
  })

  it('모델별 주간 한도는 이름을 붙여 푼다', async () => {
    useApi({
      getAccountUsage: vi.fn(async () =>
        account({ fiveHour: null, sevenDay: null, scoped: [{ name: 'Fable', percent: 12 }] })
      )
    })
    await mount(session({ usage: { model: 'claude-opus-5', contextPercent: 31 } }))
    await act(async () => byId('chat-context-ring')?.focus())
    expect(byId('chat-context-card')?.textContent).toContain('Fable 주간 한도 12%')
  })

  it('찬 정도를 모르는 빈 고리의 카드는 모른다고 한 줄 말한다', async () => {
    await mount(session()) // 값은 계정 사용량뿐
    await act(async () => byId('chat-context-ring')?.focus())
    expect(byId('chat-context-unknown')?.textContent).toBe('대화가 찬 정도는 아직 몰라요')
    expect(byId('chat-context-percent')).toBeNull()
  })

  it('카드는 이름이 있다', async () => {
    await mount(session({ usage: { model: 'claude-opus-5', contextPercent: 42 } }))
    await act(async () => byId('chat-context-ring')?.focus())
    expect(byId('chat-context-card')?.getAttribute('aria-label')).toBe('대화·계정 사용량')
  })

  // 올려서·초점으로 연 카드는 입력 중이던 자리를 건드린 적이 없다 — 닫힐 때 고리로 초점을 끌어오면 안 된다.
  // 눌러서 카드 안으로 들어갔을 때만 닫으며 고리로 돌아온다
  // 올려서 연 카드를 마우스가 떠나 닫을 때, 입력칸에서 글을 쓰던 초점을 고리로 끌어오면 안 된다
  it('올려서 연 카드가 마우스를 따라 닫혀도 쓰던 초점은 그대로다', async () => {
    await mount(session({ usage: { model: 'claude-opus-5', contextPercent: 42 } }))
    const input = document.createElement('input')
    document.body.appendChild(input)
    input.focus()
    const ring = byId('chat-context-ring')!
    const pointer = async (type: 'pointerover' | 'pointerout', wait: number): Promise<void> => {
      await act(async () => {
        ring.dispatchEvent(new MouseEvent(type, { bubbles: true, relatedTarget: document.body }))
        await new Promise((resolve) => setTimeout(resolve, wait))
      })
    }
    await pointer('pointerover', 200)
    expect(byId('chat-context-card')).not.toBeNull()
    expect(document.activeElement).toBe(input)
    await pointer('pointerout', 300)
    expect(byId('chat-context-card')).toBeNull()
    expect(document.activeElement).toBe(input)
  })

  it('닫을 때 초점 — 카드 안으로 들어갔을 때만 고리로 돌아온다', async () => {
    await mount(session({ usage: { model: 'claude-opus-5', contextPercent: 42 } }))
    const outside = document.createElement('input')
    document.body.appendChild(outside)
    const ring = byId('chat-context-ring')!
    await act(async () => ring.focus())
    expect(byId('chat-context-card')).not.toBeNull()
    await act(async () => outside.focus())
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0))
    })
    expect(byId('chat-context-card')).toBeNull()
    expect(document.activeElement).toBe(outside)

    // 눌러서 열면 카드 안으로 들어간다 — Esc 로 닫으면 고리로 돌아온다
    await act(async () => ring.click())
    expect(byId('chat-context-card')?.contains(document.activeElement)).toBe(true)
    await act(async () => {
      document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
    })
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0))
    })
    expect(byId('chat-context-card')).toBeNull()
    expect(document.activeElement).toBe(ring)
  })

  it('고급 표시를 켜면 고리 옆에 숫자가 붙는다', async () => {
    useWorkbench.setState({ uiPrefs: { showFileExtensions: false, showChatMeters: true } })
    await mount(session({ usage: { model: 'claude-opus-5', contextPercent: 42 } }))
    expect(byId('chat-context-ring')?.textContent).toBe('42%')
    useWorkbench.setState({ uiPrefs: { showFileExtensions: false, showChatMeters: false } })
  })
})

describe('엔진·모델 메뉴', () => {
  it('단추에 엔진 이름과 모델을 보이고, 모델이 없으면 기본 모델이라고 쓴다', async () => {
    await mount(session())
    expect(byId('chat-model')?.textContent).toBe('Claude · 기본 모델')
  })

  it('모델을 고르면 설정의 model 만 바꿔 저장한다', async () => {
    const api = useApi({
      getEngineSettings: vi.fn(async () => ({ engine: 'claude', draftModel: 'opus' }))
    })
    await mount(session())
    await openByKey('chat-model')
    const items = [
      ...document.querySelectorAll('[role="menuitemradio"]:not([data-testid^="chat-effort-"])')
    ]
    expect(items.map((i) => i.textContent)).toEqual(['기본 모델', 'fable', 'opus', 'sonnet'])
    await act(async () => (items[3] as HTMLElement).click())
    expect(api.setEngineSettings).toHaveBeenCalledWith({
      engine: 'claude',
      draftModel: 'opus',
      model: 'sonnet'
    })
  })

  it('저장을 못 하면 한 줄로 알린다', async () => {
    useApi({
      setEngineSettings: vi.fn(async () => {
        throw new Error('disk')
      })
    })
    await mount(session())
    await openByKey('chat-model')
    const item = document.querySelectorAll(
      '[role="menuitemradio"]:not([data-testid^="chat-effort-"])'
    )[2] as HTMLElement
    await act(async () => item.click())
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0))
    })
    expect(byId('chat-bottom-error')?.textContent).toBe('모델을 바꾸지 못했어요')
  })

  it('effort — 생각 깊이를 고르면 설정의 effort 만 바꿔 저장한다', async () => {
    const api = useApi({
      getEngineSettings: vi.fn(async () => ({
        engine: 'claude',
        model: 'opus',
        draftModel: 'sonnet'
      }))
    })
    await mount(session())
    await openByKey('chat-model')
    const levels = [...document.querySelectorAll('[data-testid^="chat-effort-"]')]
    expect(levels.map((i) => i.textContent)).toEqual([
      '기본 깊이',
      '얕게',
      '보통',
      '깊게',
      '더 깊게',
      '가장 깊게'
    ])
    await act(async () => byId('chat-effort-high')?.click())
    expect(api.setEngineSettings).toHaveBeenCalledWith({
      engine: 'claude',
      model: 'opus',
      draftModel: 'sonnet',
      effort: 'high'
    })
  })

  it('effort — 고른 깊이는 단추 글 끝에 붙고, 기본으로 되돌리면 effort 를 비운다', async () => {
    const api = useApi({
      getEngineSettings: vi.fn(async () => ({ engine: 'codex', model: 'gpt-5', effort: 'xhigh' }))
    })
    await mount(session())
    expect(byId('chat-model')?.textContent).toBe('Codex · gpt-5 · 더 깊게')
    await openByKey('chat-model')
    // codex 에는 가장 깊게(max)가 없다
    expect(byId('chat-effort-max')).toBeNull()
    await act(async () => byId('chat-effort-default')?.click())
    expect(api.setEngineSettings).toHaveBeenCalledWith({
      engine: 'codex',
      model: 'gpt-5',
      effort: undefined
    })
  })

  it('effort — 저장을 못 하면 한 줄로 알린다', async () => {
    useApi({
      setEngineSettings: vi.fn(async () => {
        throw new Error('disk')
      })
    })
    await mount(session())
    await openByKey('chat-model')
    await act(async () => byId('chat-effort-low')?.click())
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0))
    })
    expect(byId('chat-bottom-error')?.textContent).toBe('생각 깊이를 바꾸지 못했어요')
  })

  it('pi·opencode 는 AI 프로그램에게 목록을 물어 메뉴에 보인다', async () => {
    const api = useApi({
      getEngineSettings: vi.fn(async () => ({ engine: 'pi', model: 'ollama/qwen3:4b' }))
    })
    await mount(session())
    expect(byId('chat-model')?.textContent).toBe('pi · ollama/qwen3:4b')
    await openByKey('chat-model')
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0))
    })
    expect(api.listEngineModels).toHaveBeenCalled()
    const names = [
      ...document.querySelectorAll('[role="menuitemradio"]:not([data-testid^="chat-effort-"])')
    ].map((i) => i.textContent)
    // 저장된 이름이 목록에 없으면 그 이름 하나를 더해 고른 채로 둔다
    expect(names).toEqual(['기본 모델', 'zai/glm-5.3', 'ollama/qwen3:4b'])
  })

  // 설정의 다른 칸이 엔진을 바꾸면 단추도 따라간다
  it('설정에서 엔진이 바뀌면 단추 글자를 다시 읽는다', async () => {
    let engine: EngineSettings = { engine: 'claude' }
    useApi({ getEngineSettings: vi.fn(async () => engine) })
    await mount(session())
    expect(byId('chat-model')?.textContent).toBe('Claude · 기본 모델')
    engine = { engine: 'codex', model: 'gpt-5' }
    await act(async () => announceEngineSettings())
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0))
    })
    expect(byId('chat-model')?.textContent).toBe('Codex · gpt-5')
  })

  it('"설정에서 AI 바꾸기" 는 설정 화면으로 간다', async () => {
    await mount(session())
    await openByKey('chat-model')
    await act(async () => byId('chat-model-settings')?.click())
    expect(useWorkbench.getState()).toMatchObject({
      settingsOpen: true,
      settingsSection: 'ai-settings'
    })
  })
})

describe('묻는 방식 메뉴', () => {
  it('지금 묻는 방식을 보이고, 전부 바로는 위험 표시를 단다', async () => {
    await mount(session({ permissionMode: 'all' }))
    const button = byId('chat-mode')
    expect(button?.textContent).toBe('전부 바로')
    expect(button?.getAttribute('data-risky')).toBe('true')
    await mount(session({ permissionMode: 'ask' }))
    expect(document.querySelectorAll('[data-testid="chat-mode"]')[1]?.textContent).toBe('물어보기')
  })

  it('고르면 설정과 같은 길(setChatDefaults)로 저장하고 화면 값도 바로 바꾼다', async () => {
    const api = useApi()
    const chat = session()
    await mount(chat)
    await openByKey('chat-mode')
    const items = [...document.querySelectorAll('[role="menuitemradio"]')]
    expect(items.map((i) => i.textContent)).toEqual(['물어보기', '파일 고치기는 바로', '전부 바로'])
    await act(async () => (items[1] as HTMLElement).click())
    expect(chat.setPermissionMode).toHaveBeenCalledWith('edits')
    expect(api.setChatDefaults).toHaveBeenCalledWith({ permissionMode: 'edits' })
  })

  it('맨 아래 "설정에서 더 보기" 는 설정의 채팅 묶음으로 간다', async () => {
    await mount(session())
    await openByKey('chat-mode')
    await act(async () => byId('chat-mode-settings')?.click())
    expect(useWorkbench.getState()).toMatchObject({
      settingsOpen: true,
      settingsSection: 'settings-chat'
    })
  })

  it('저장이 실패하면 되돌리고 알린다', async () => {
    useApi({
      setChatDefaults: vi.fn(async () => {
        throw new Error('disk')
      })
    })
    const chat = session()
    await mount(chat)
    await openByKey('chat-mode')
    const item = document.querySelectorAll('[role="menuitemradio"]')[2] as HTMLElement
    await act(async () => item.click())
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0))
    })
    expect(chat.setPermissionMode).toHaveBeenLastCalledWith('ask')
    expect(byId('chat-bottom-error')?.textContent).toBe('묻는 방식을 바꾸지 못했어요')
  })
})
