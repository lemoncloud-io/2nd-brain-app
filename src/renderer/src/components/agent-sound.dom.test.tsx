// @vitest-environment jsdom
// 답 끝 소리 대화상자 — 소리 둘·끄기·나중에/저장. 저장해야 값이 남는다.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { readAgentSound, writeAgentSound } from '../lib/agent-sound-pref'
import { AgentSoundDialog } from './agent-sound'

const play = vi.fn()
const prime = vi.fn()
vi.mock('../lib/agent-sound-player', () => ({ playAgentSound: (s: string) => play(s) }))
vi.mock('../lib/audio-context', async (original) => ({
  ...(await original<typeof import('../lib/audio-context')>()),
  primeAudio: () => prime(),
  warnAudio: vi.fn()
}))

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let root: Root
const onClose = vi.fn()

const byId = (testId: string): HTMLElement | null =>
  document.querySelector<HTMLElement>(`[data-testid="${testId}"]`)

beforeEach(async () => {
  play.mockClear()
  prime.mockClear()
  onClose.mockClear()
  window.localStorage.clear()
  root = createRoot(document.body.appendChild(document.createElement('div')))
})

const open = async (): Promise<void> => {
  await act(async () => root.render(<AgentSoundDialog onClose={onClose} />))
}

afterEach(() => {
  act(() => root.unmount())
  document.body.innerHTML = ''
})

describe('답 끝 소리 대화상자', () => {
  it('role=dialog 안에 소리 둘·끄기·나중에·저장이 있다', async () => {
    await open()
    const dialog = document.querySelector('[role="dialog"]')
    expect(dialog?.querySelector('[data-testid="agent-sound"]')).not.toBeNull()
    expect(byId('agent-sound-card:chirp')).not.toBeNull()
    expect(byId('agent-sound-card:two-tone')).not.toBeNull()
    for (const id of ['agent-sound-mute', 'agent-sound-later', 'agent-sound-save']) {
      expect(byId(id)).not.toBeNull()
    }
  })

  it('처음에는 끄기가 골라져 있다 — 값이 없으면 조용한 기본이다', async () => {
    await open()
    expect(byId('agent-sound-mute')?.getAttribute('aria-pressed')).toBe('true')
  })

  it('소리를 골라 저장하면 값이 남는다 — 다시 열면 그 소리가 골라져 있다', async () => {
    await open()
    await act(async () => byId('agent-sound-pick:two-tone')?.click())
    expect(byId('agent-sound-card:two-tone')?.getAttribute('data-picked')).toBe('true')
    // 저장 전에는 남지 않는다
    expect(readAgentSound()).toBe('off')
    await act(async () => byId('agent-sound-save')?.click())
    expect(readAgentSound()).toBe('two-tone')
    expect(onClose).toHaveBeenCalledTimes(1)
    await open()
    expect(byId('agent-sound-card:two-tone')?.getAttribute('data-picked')).toBe('true')
  })

  // 저장 단추를 누르는 몸짓 안에서 깨워 둔다 — 켠 직후 첫 답부터 소리가 나게
  it('소리를 골라 저장하면 그 몸짓 안에서 오디오를 깨우고, 끄기를 저장하면 깨우지 않는다', async () => {
    await open()
    await act(async () => byId('agent-sound-pick:chirp')?.click())
    await act(async () => byId('agent-sound-save')?.click())
    expect(prime).toHaveBeenCalledTimes(1)
    prime.mockClear()
    writeAgentSound('chirp')
    await open()
    await act(async () => byId('agent-sound-mute')?.click())
    await act(async () => byId('agent-sound-save')?.click())
    expect(prime).not.toHaveBeenCalled()
  })

  it('나중에는 저장하지 않고 닫는다', async () => {
    writeAgentSound('chirp')
    await open()
    await act(async () => byId('agent-sound-pick:two-tone')?.click())
    await act(async () => byId('agent-sound-later')?.click())
    expect(onClose).toHaveBeenCalledTimes(1)
    expect(readAgentSound()).toBe('chirp')
  })

  it('끄기를 저장하면 꺼진 값이 남는다', async () => {
    writeAgentSound('chirp')
    await open()
    expect(byId('agent-sound-mute')?.getAttribute('aria-pressed')).toBe('false')
    await act(async () => byId('agent-sound-mute')?.click())
    await act(async () => byId('agent-sound-save')?.click())
    expect(readAgentSound()).toBe('off')
  })

  it('들어 보기는 그 소리를 재생기에 건네고, 고르기·저장은 건드리지 않는다', async () => {
    await open()
    await act(async () => byId('agent-sound-play:chirp')?.click())
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0))
    })
    expect(prime).toHaveBeenCalled()
    expect(play).toHaveBeenCalledWith('chirp')
    expect(readAgentSound()).toBe('off')
  })
})
