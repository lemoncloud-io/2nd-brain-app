// @vitest-environment jsdom
// 채팅 칸의 지금 AI·묻는 방식 줄 — 설정에 있는 값을 보여 주기만 하고, 누르면 설정의 그 묶음으로 간다.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { useWorkbench } from '../../store/workbench'
import { announceEngineSettings } from '../../lib/engine-settings-sync'
import { ChatModeLine } from './chat-mode-line'
import type { ChatPermissionMode } from '../../../../shared/chat-permission'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let root: Root
let host: HTMLDivElement
let engine: { engine: 'claude' | 'codex'; model: string | null }

beforeEach(() => {
  engine = { engine: 'claude', model: 'sonnet' }
  window.api = {
    getEngineSettings: vi.fn(() => Promise.resolve({ ...engine }))
  } as unknown as typeof window.api
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  useWorkbench.setState({ view: 'doc' })
})

afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

const render = async (mode: ChatPermissionMode): Promise<HTMLElement | null> => {
  await act(async () => root.render(<ChatModeLine permissionMode={mode} />))
  return host.querySelector<HTMLElement>('[data-testid="chat-mode-line"]')
}

describe('ChatModeLine — 지금 쓰는 AI 와 묻는 방식', () => {
  it('설정의 AI·모델·묻는 방식을 한 줄로 보인다', async () => {
    const line = await render('ask')
    expect(line?.textContent).toContain('Claude')
    expect(line?.textContent).toContain('sonnet')
    expect(line?.textContent).toContain('물어보기')
    expect(line?.getAttribute('data-risky')).toBe('false')
  })

  it('전부 바로는 위험하다고 강조한다', async () => {
    const line = await render('all')
    expect(line?.textContent).toContain('전부 바로')
    expect(line?.getAttribute('data-risky')).toBe('true')
  })

  it('누르면 설정의 채팅 묶음으로 간다', async () => {
    const line = await render('ask')
    act(() => line?.click())
    expect(useWorkbench.getState().view).toBe('settings')
  })

  it('설정에서 AI 를 바꾸면 다시 읽는다', async () => {
    const line = await render('edits')
    engine = { engine: 'codex', model: null }
    await act(async () => announceEngineSettings())
    expect(line?.textContent).toContain('Codex')
    expect(line?.textContent).not.toContain('sonnet')
  })
})
