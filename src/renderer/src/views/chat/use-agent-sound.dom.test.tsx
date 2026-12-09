// @vitest-environment jsdom
// 답 끝 소리 — 세션의 answerDone 신호가 바뀔 때 재생기를 부른다. 끄면 부르지 않는다.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { writeAgentSound } from '../../lib/agent-sound-pref'
import { useAgentSound } from './use-agent-sound'
import type { ChatSession } from './use-chat-session'

const play = vi.fn()
vi.mock('../../lib/agent-sound-player', () => ({ playAgentSound: (s: string) => play(s) }))
vi.mock('../../lib/audio-context', async (original) => ({
  ...(await original<typeof import('../../lib/audio-context')>()),
  warnAudio: vi.fn()
}))

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

type Done = ChatSession['answerDone']
const Probe = ({ done }: { done: Done }): null => {
  useAgentSound(done)
  return null
}

let root: Root
const render = async (done: Done): Promise<void> => {
  await act(async () => root.render(<Probe done={done} />))
  // 재생기는 동적 import 로 받는다 — 약속이 돈 뒤
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0))
  })
}

beforeEach(() => {
  play.mockClear()
  window.localStorage.clear()
  root = createRoot(document.createElement('div'))
})

afterEach(() => {
  act(() => root.unmount())
  vi.restoreAllMocks()
})

describe('답 끝 소리 — 세션 연결', () => {
  it('고른 소리는 답이 끝날 때마다 한 번 난다', async () => {
    writeAgentSound('two-tone')
    await render(null)
    await render({ conversationId: 'c1', seq: 1 })
    expect(play).toHaveBeenCalledTimes(1)
    expect(play).toHaveBeenCalledWith('two-tone')
    // 같은 신호로 다시 그려도 더 나지 않는다
    await render({ conversationId: 'c1', seq: 1 })
    expect(play).toHaveBeenCalledTimes(1)
    // 다른 대화의 답이 끝나도 난다
    await render({ conversationId: 'c2', seq: 2 })
    expect(play).toHaveBeenCalledTimes(2)
  })

  it('끄면 재생기를 부르지 않는다', async () => {
    writeAgentSound('off')
    await render(null)
    await render({ conversationId: 'c1', seq: 1 })
    expect(play).not.toHaveBeenCalled()
  })

  it('저장한 값이 바뀌면 다음 답부터 그 소리를 낸다', async () => {
    writeAgentSound('chirp')
    await render({ conversationId: 'c1', seq: 1 })
    await render({ conversationId: 'c1', seq: 2 })
    expect(play).toHaveBeenLastCalledWith('chirp')
    writeAgentSound('off')
    await render({ conversationId: 'c1', seq: 3 })
    expect(play).toHaveBeenCalledTimes(1)
  })

  it('앱을 열 때 이미 있던 신호는 소리를 내지 않는다', async () => {
    writeAgentSound('chirp')
    await render({ conversationId: 'c1', seq: 4 })
    expect(play).not.toHaveBeenCalled()
  })

  it('저장소가 던져도 소리 없이 지나간다', async () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('blocked')
    })
    await render(null)
    await render({ conversationId: 'c1', seq: 1 })
    expect(play).not.toHaveBeenCalled()
  })
})
