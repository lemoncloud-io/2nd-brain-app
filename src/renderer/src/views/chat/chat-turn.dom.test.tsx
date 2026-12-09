// @vitest-environment jsdom
// 답 턴의 실행 단계 줄 — 단계가 없으면 줄을 세우지 않는다("0단계 실행" 같은 빈 줄이 없다)
import { afterEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { messages } from '../../../../shared/i18n'
import { LiveElapsed, RefChips, TurnSteps } from './chat-message-parts'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const ko = messages('ko')
const roots: Root[] = []

const render = (node: React.ReactNode): HTMLElement => {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  act(() => root.render(node))
  return container
}

afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
  vi.useRealTimers()
})

describe('TurnSteps — 답 턴의 실행 단계 접힘 줄', () => {
  it('단계 수를 접힌 한 줄로 말하고 펴면 단계마다 한 줄이다', () => {
    const c = render(<TurnSteps steps={['문서 읽는 중 apple.md', '찾는 중 사과']} />)
    const line = c.querySelector<HTMLDetailsElement>('[data-testid="chat-steps"]')!
    expect(line.open).toBe(false)
    expect(line.querySelector('summary')!.textContent).toContain(ko.chatView.turn.steps(2))
    expect(line.querySelectorAll('li')).toHaveLength(2)
  })

  it('단계가 없으면 아무것도 그리지 않는다', () => {
    const c = render(<TurnSteps steps={[]} />)
    expect(c.querySelector('[data-testid="chat-steps"]')).toBeNull()
  })
})

describe('LiveElapsed — 답하는 중인 턴의 걸린 시간 줄', () => {
  it('턴이 시작된 시각부터 1초마다 다시 센다', () => {
    vi.useFakeTimers()
    vi.setSystemTime(10_000)
    const c = render(<LiveElapsed since={() => 10_000} />)
    const line = (): string | null | undefined =>
      c.querySelector('[data-testid="chat-live-elapsed"]')?.textContent
    expect(line()).toBe(ko.common.elapsed(0))
    act(() => vi.advanceTimersByTime(3_000))
    expect(line()).toBe(ko.common.elapsed(3))
  })

  it('시작 시각을 모르면 줄을 그리지 않는다', () => {
    const c = render(<LiveElapsed since={() => null} />)
    expect(c.querySelector('[data-testid="chat-live-elapsed"]')).toBeNull()
  })
})

describe('RefChips — 답이 참고한 페이지', () => {
  it('칩 앞에 "참고한 페이지" 글을 붙인다', () => {
    const c = render(<RefChips rels={['wiki/apple.md']} />)
    const refs = c.querySelector('[data-testid="chat-refs"]')!
    expect(refs.firstElementChild!.textContent).toBe(ko.chatView.turn.looked)
    expect(refs.querySelectorAll('button')).toHaveLength(1)
  })
})
