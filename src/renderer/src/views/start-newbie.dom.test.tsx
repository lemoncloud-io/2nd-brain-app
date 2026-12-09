// @vitest-environment jsdom
// 처음 쓰는 사람 테스트(2026-12-07) — 시작하기.
// s02: N#21 첫 문단 · N#23 준비 요약 접기 · N#24 건너뜀 표시 · UX#19 끝난 단계 다시 열기
// s03: N#9 GitHub 안내 · N#10 GitHub 실패 다음 할 일 · N#20 설치 실패 다음 할 일 · N#25 직접 설치 말 · UX#10 주 단추 하나
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { SetupContext } from '../hooks/use-setup'
import type { SetupState } from '../hooks/use-setup-state'
import { ChatContext } from './chat/chat-context'
import type { ChatSession } from './chat/use-chat-session'
import { ViewContext } from '../components/layout/view-id'
import { useWorkbench } from '../store/workbench'
import { StartView } from './start-view'
import { VaultCreate } from '../components/start/vault-create'
import { messages } from '../../../shared/i18n'

const ko = messages('ko')

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const roots: Root[] = []

const session = (): ChatSession => ({ draft: '', setDraft: vi.fn() }) as unknown as ChatSession

const setup = (over: Partial<SetupState>): SetupState =>
  ({
    vault: 'ok',
    engine: 'ok',
    engineKind: 'claude',
    engineStatus: null,
    journey: { clippings: 0, ingested: false, merged: false },
    remote: null,
    remoteKnown: true,
    github: null,
    sync: {} as SetupState['sync'],
    error: null,
    refresh: vi.fn(),
    refreshJourney: vi.fn(),
    receiveTeamChanges: vi.fn(),
    refreshGithub: vi.fn(),
    ...over
  }) as SetupState

const installApi = (api: Record<string, unknown> = {}): void => {
  ;(window as unknown as { api: unknown }).api = {
    saveChatToWiki: vi.fn(async () => ({ ok: true as const, path: 'Clippings/sample.md' })),
    readWikiPage: async () => ({ error: '없음' }),
    getVaultStatus: async () => ({ vaultDir: '/tmp/vault' }),
    getOnboardingPurpose: async () => null,
    setOnboardingPurpose: vi.fn(async (text: string) => text),
    ...api
  }
}

// 시작하기 화면이 보이는 자리에서 그린다 — 첫 실행의 첫 화면은 사용 안내라(store/document.ts) 기본값에 기대지 않는다
beforeEach(() => useWorkbench.setState({ view: 'start' }))

afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
  delete (window as unknown as { api?: unknown }).api
  localStorage.clear()
  useWorkbench.setState(useWorkbench.getInitialState())
})

const render = async (
  node: React.ReactNode,
  over: Partial<SetupState> = {}
): Promise<HTMLElement> => {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  await act(async () => {
    root.render(
      <SetupContext.Provider value={setup(over)}>
        <ChatContext.Provider value={session()}>
          <ViewContext.Provider value="start">{node}</ViewContext.Provider>
        </ChatContext.Provider>
      </SetupContext.Provider>
    )
  })
  return container
}

// 첫 실행 덮개는 body 아래 포털에 그린다 — 화면 전체에서 찾는다
const byTestId = (container: HTMLElement, id: string): HTMLElement | null =>
  (container.ownerDocument ?? document).querySelector(`[data-testid="${id}"]`)

const click = async (el: HTMLElement): Promise<void> => {
  await act(async () => {
    el.dispatchEvent(new MouseEvent('click', { bubbles: true }))
  })
}

/** 채움(주) 단추 수 — Saffron 채움은 bg-primary */
const filled = (root: HTMLElement): HTMLElement[] =>
  [...root.querySelectorAll<HTMLElement>('button')].filter((b) =>
    /(^|\s)bg-primary(\s|$)/.test(b.className)
  )

describe('s02 시작하기 구조', () => {
  // 첫 실행 덮개(2026-12-08)에는 소개 문단이 없다 — 질문 하나만. 문단은 끝낸 사람이 다시 여는 시작하기에 있다
  it('N#21 첫 문단은 한 문장이고 구독 사용량 설명은 단계 안에 있다', async () => {
    installApi()
    localStorage.setItem('second-brain.start.done', '1')
    const container = await render(<StartView />, { vault: 'none' })
    expect(container.textContent).toContain(ko.start.intro)
    expect(ko.start.intro.split(/[.。]\s*/).filter(Boolean)).toHaveLength(1)
    expect(ko.start.intro).not.toContain('구독')
  })

  it('N#23 준비를 마치면 준비 단계는 접힌 한 줄 요약이고, GitHub에 올리기는 나중에 할 것으로 따로 있다', async () => {
    installApi()
    localStorage.setItem('second-brain.start.done', '1')
    const container = await render(<StartView />)
    const done = byTestId(container, 'start-setup-done') as HTMLDetailsElement
    expect(done.tagName).toBe('DETAILS')
    expect(done.open).toBe(false)
    expect(done.querySelector('[data-testid="start-step-engine"]')).not.toBeNull()
    expect(done.querySelector('[data-testid="start-step-publish"]')).toBeNull()
    const later = byTestId(container, 'start-later')!
    expect(later.textContent).toContain(ko.start.laterTitle)
    expect(later.querySelector('[data-testid="start-step-publish"]')).not.toBeNull()
    // 처음 2걸음의 1·2 와 겹치지 않게 나중에 할 것에는 번호가 없다
    expect(later.querySelector('[aria-hidden].rounded-full')!.textContent).toBe('')
  })

  it('N#24 GitHub을 건너뛰면 체크 대신 빈 원과 건너뜀이 보인다', async () => {
    installApi({ getOnboardingPurpose: async () => '팀 지식' })
    const container = await render(<StartView />, {
      vault: 'none',
      github: { loggedIn: false }
    })
    await click(byTestId(container, 'github-later')!)
    const step = byTestId(container, 'start-step-github')!
    expect(step.getAttribute('data-skipped')).toBe('true')
    expect(byTestId(container, 'start-step-skipped-github')!.textContent).toBe(ko.start.skipped)
    expect(step.querySelector('svg.lucide-check')).toBeNull()
  })

  it('UX#19 끝난 목적 단계의 머리를 누르면 다시 열려 적어 둔 답을 고칠 수 있다', async () => {
    installApi({ getOnboardingPurpose: async () => '팀 지식' })
    const container = await render(<StartView />, {
      vault: 'none',
      github: { loggedIn: false }
    })
    expect(byTestId(container, 'purpose-ask')).toBeNull()
    // 첫 실행 덮개의 단계 막대 — 끝낸 단계를 누르면 그 단계가 덮개의 지금 화면이 된다
    const reopen = byTestId(container, 'start-step-reopen-purpose')!
    expect(byTestId(container, 'start-step-purpose')!.getAttribute('aria-current')).toBeNull()
    await click(reopen)
    expect(byTestId(container, 'start-step-purpose')!.getAttribute('aria-current')).toBe('step')
    expect(byTestId(container, 'onboarding-step')!.dataset.step).toBe('purpose')
    const input = byTestId(container, 'purpose-ask')!.querySelector('textarea, input') as
      HTMLTextAreaElement | HTMLInputElement
    expect(input.value).toBe('팀 지식')
  })
})

describe('s03 연결 단계 말', () => {
  it('N#9 GitHub 단계는 선택임을 먼저 말하고 저장소라는 말을 쓰지 않는다', async () => {
    installApi({ getOnboardingPurpose: async () => '팀 지식' })
    const container = await render(<StartView />, { vault: 'none', github: { loggedIn: false } })
    const first = byTestId(container, 'github-login-state')!.textContent!
    expect(first).toBe(ko.onboarding.githubRequired)
    expect(first.startsWith('선택')).toBe(true)
    expect(first).toContain('안 해도')
    expect(ko.onboarding.githubRequired + ko.onboarding.githubPrivateNote).not.toContain('저장소')
  })

  it('N#10 GitHub 로그인이 실패하면 다시 누르거나 나중에 하기로 넘어가도 된다고 말한다', async () => {
    installApi({
      getOnboardingPurpose: async () => '팀 지식',
      githubAuthStart: async () => ({ ok: false, reason: '연결이 끊겼어요' })
    })
    const container = await render(<StartView />, { vault: 'none', github: { loggedIn: false } })
    await click(byTestId(container, 'github-login-start')!)
    expect(byTestId(container, 'github-login-error')).not.toBeNull()
    expect(byTestId(container, 'github-login-next')!.textContent).toBe(
      ko.vaultSetup.githubLoginNext
    )
  })

  it('N#20 설치·로그인 창 실패 문장은 다음 할 일을 함께 말한다', () => {
    expect(ko.engineConnect.installStartFailed).toContain('다시 눌러')
    expect(ko.engineConnect.installStartFailed).toContain(ko.engineConnect.manual)
    expect(ko.engineConnect.loginOpenFailed).toContain('다시 눌러')
    // 실패 문장이 가리키는 단추 이름은 화면의 직접 설치 단추와 같아야 찾는다
    expect(ko.engineConnect.installFailed('Claude')).toContain(ko.engineConnect.manual)
    expect(ko.engineConnect.installNotFound('Claude')).toContain(ko.engineConnect.manual)
    expect(ko.engineConnect.installStalled('Claude')).toContain(ko.engineConnect.manual)
  })

  it('N#25 직접 설치는 최후 수단이라 겁주지 않고, 터미널이 아예 필요 없다고 하지 않는다', () => {
    expect(ko.engineConnect.manual).not.toContain('최후')
    expect(ko.engineConnect.missingIntro('Claude', 'Claude')).not.toContain('열 필요는 없어요')
    expect(ko.engineConnect.missingIntro('Claude', 'Claude')).toContain('보통은')
  })

  it('UX#10 팀 보관함 받기를 펼쳐도 보관함 단계의 채움 단추는 하나다', async () => {
    installApi({ listTeamVaults: async () => ({ ok: true, vaults: [], invitations: [] }) })
    const container = await render(<VaultCreate starter={{ github: false }} onResult={vi.fn()} />, {
      github: { loggedIn: false }
    })
    await click(byTestId(container, 'vault-import-open')!)
    expect(byTestId(container, 'vault-import')).not.toBeNull()
    expect(filled(container).map((b) => b.dataset.testid)).toEqual(['vault-starter-create'])
  })
})
