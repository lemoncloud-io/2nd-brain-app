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

const mount = (ready = true): HTMLElement => {
  const setup = { engine: 'ok', vault: ready ? 'ok' : 'missing' } as unknown as SetupState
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

  it('영어로 바꾸면 영어 안내를 보인다', () => {
    const host = mount()
    act(() => applyLanguage('en'))
    expect(host.querySelector('h1')!.textContent).toBe('Guide')
    expect(at(host, 'guide-go-chat').textContent).toContain('Open chat')
  })
})
