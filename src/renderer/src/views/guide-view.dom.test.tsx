// @vitest-environment jsdom
// 사용 안내 — 흐름 4걸음·화면 둘러보기·자주 묻는 질문, 걸음 단추는 그 일을 하는 자리로 데려간다.
import { afterEach, describe, expect, it } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { SetupContext } from '../hooks/use-setup'
import type { SetupState } from '../hooks/use-setup-state'
import { useWorkbench } from '../store/workbench'
import { applyLanguage } from '../lib/i18n'
import { GuideView } from './guide-view'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const roots: Root[] = []
afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
  act(() => applyLanguage('ko'))
  useWorkbench.setState(useWorkbench.getInitialState())
})

const mount = (ready: boolean | Pick<SetupState, 'engine' | 'vault'> = true): HTMLElement => {
  const state = typeof ready === 'boolean' ? { engine: 'ok', vault: ready ? 'ok' : 'none' } : ready
  const setup = state as unknown as SetupState
  const host = document.body.appendChild(document.createElement('div'))
  const root = createRoot(host)
  roots.push(root)
  act(() =>
    root.render(
      <SetupContext.Provider value={setup}>
        <GuideView />
      </SetupContext.Provider>
    )
  )
  return host
}

const at = (host: HTMLElement, id: string): HTMLElement =>
  host.querySelector<HTMLElement>(`[data-testid="${id}"]`)!

describe('사용 안내', () => {
  it('흐름 4걸음·화면 둘러보기·자주 묻는 질문을 h1 아래 h2 로 보인다', () => {
    const host = mount()
    expect(host.querySelector('h1')!.textContent).toBe('사용 안내')
    expect([...host.querySelectorAll('h2')].map((h) => h.textContent)).toEqual([
      'Doki는 이렇게 써요',
      '화면 둘러보기',
      '자주 묻는 질문'
    ])
    expect(host.querySelectorAll('[data-testid^="guide-step-"]')).toHaveLength(4)
    expect(host.querySelectorAll('[data-testid="guide-faq"] details').length).toBeGreaterThan(3)
  })

  it('걸음 단추는 자료·위키 초안·승인·채팅 자리로 데려간다', () => {
    const host = mount()
    act(() => at(host, 'guide-go-sources').click())
    expect(useWorkbench.getState()).toMatchObject({
      view: 'knowledge',
      knowledgeSection: 'sources'
    })
    act(() => at(host, 'guide-go-ingest').click())
    expect(useWorkbench.getState()).toMatchObject({ chatOpen: true, chatTab: 'ingest' })
    act(() => at(host, 'guide-go-review').click())
    expect(useWorkbench.getState()).toMatchObject({ view: 'knowledge', knowledgeSection: 'review' })
    act(() => at(host, 'guide-go-chat').click())
    expect(useWorkbench.getState()).toMatchObject({ chatOpen: true, chatTab: 'chat' })
  })

  it('준비가 안 끝났으면 맨 위에서 시작하기로 보내고, 끝났으면 그 줄이 없다', () => {
    const host = mount(false)
    act(() => at(host, 'guide-start').click())
    expect(useWorkbench.getState().view).toBe('start')
    const ready = mount(true)
    expect(ready.querySelector('[data-testid="guide-setup"]')).toBeNull()
  })

  // 앱이 뜬 직후 준비 상태를 읽는 동안에는 준비를 끝낸 사람에게도 "아직 준비 전" 이 깜빡였다
  it('준비 상태를 확인하는 동안에는 시작하기로 보내는 줄을 띄우지 않는다', () => {
    const host = mount({ engine: 'checking', vault: 'ok' })
    expect(host.querySelector('[data-testid="guide-setup"]')).toBeNull()
  })

  // 첫 실행 자동 열기는 이 장이 아니라 소개 투어가 맡는다(components/start-landing.tsx) — 여기선 투어를 다시 여는 단추만
  it('화면 둘러보기의 소개 투어 보기는 투어를 연다', () => {
    const host = mount()
    act(() => at(host, 'guide-tour-open').click())
    expect(useWorkbench.getState().tourOpen).toBe(true)
  })

  it('영어로 바꾸면 영어 안내를 보인다', () => {
    const host = mount()
    act(() => applyLanguage('en'))
    expect(host.querySelector('h1')!.textContent).toBe('Guide')
    expect(at(host, 'guide-go-chat').textContent).toContain('Open chat')
  })
})
