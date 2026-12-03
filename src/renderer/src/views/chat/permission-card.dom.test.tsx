// @vitest-environment jsdom
// 승인 카드 — 원문은 "자세히" 로 접혀 있다가 펼치면 전체가 보이고, 단추 셋이 각 답을 돌려준다.
import { afterEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { PermissionCard } from './permission-card'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const roots: Root[] = []

afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
})

const mount = (tool: string, target: string, onAnswer = vi.fn()): ReturnType<typeof vi.fn> => {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  act(() => root.render(<PermissionCard tool={tool} target={target} onAnswer={onAnswer} />))
  return onAnswer
}

const button = (testId: string): HTMLButtonElement | null =>
  document.querySelector(`[data-testid="${testId}"]`)

describe('PermissionCard', () => {
  it('한국어 한 줄만 보이고 원문은 자세히를 눌러야 보인다', () => {
    mount('Bash', 'date')
    const card = document.querySelector('[data-testid="chat-permission-card"]')
    expect(card?.textContent).toContain('허용할까요?')
    expect(card?.textContent).not.toContain('Bash date')
    expect(document.querySelector('[data-testid="chat-permission-raw"]')).toBeNull()
    act(() => button('chat-permission-more')?.click())
    expect(button('chat-permission-more')?.getAttribute('aria-expanded')).toBe('true')
    expect(document.querySelector('[data-testid="chat-permission-raw"]')?.textContent).toBe(
      'Bash date'
    )
  })

  it('긴 원문도 펼치면 자르지 않는다', () => {
    const long = `Bash ${'x'.repeat(200)}`
    mount('Bash', 'x'.repeat(200))
    act(() => button('chat-permission-more')?.click())
    expect(document.querySelector('[data-testid="chat-permission-raw"]')?.textContent).toBe(long)
  })

  it('계속 허용이 무엇을 다시 묻지 않는지 말한다', () => {
    mount('Bash', 'date')
    const scope = document.querySelector('[data-testid="chat-permission-scope"]')
    expect(scope?.textContent).toContain('같은 명령')
    expect(button('chat-permission-session')?.getAttribute('aria-describedby')).toBe(scope?.id)
  })

  it('단추 셋이 각 답을 돌려준다', () => {
    const onAnswer = mount('Bash', 'date')
    act(() => button('chat-permission-allow')?.click())
    act(() => button('chat-permission-session')?.click())
    act(() => button('chat-permission-deny')?.click())
    expect(onAnswer).toHaveBeenNthCalledWith(1, 'allow')
    expect(onAnswer).toHaveBeenNthCalledWith(2, 'session')
    expect(onAnswer).toHaveBeenNthCalledWith(3, 'deny')
  })
})
