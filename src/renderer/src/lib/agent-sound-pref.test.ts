// @vitest-environment jsdom
// 답 끝 소리 값 — 저장한 값이 다시 읽히고, 저장소가 던지거나 엉뚱한 값이면 기본으로 돌아간다.
import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  AGENT_SOUNDS,
  DEFAULT_AGENT_SOUND,
  readAgentSound,
  writeAgentSound
} from './agent-sound-pref'

afterEach(() => {
  vi.restoreAllMocks()
  window.localStorage.clear()
})

describe('답 끝 소리 값', () => {
  it('처음에는 기본값이다 — 조용하다', () => {
    expect(readAgentSound()).toBe(DEFAULT_AGENT_SOUND)
    expect(DEFAULT_AGENT_SOUND).toBe('off')
  })

  it('저장한 값이 다시 읽힌다 — 소리마다, 그리고 끄기도', () => {
    for (const pref of [...AGENT_SOUNDS, 'off'] as const) {
      writeAgentSound(pref)
      expect(readAgentSound()).toBe(pref)
    }
  })

  it('모르는 값이 저장돼 있으면 기본으로 읽는다', () => {
    window.localStorage.setItem('doki:agent-sound', 'siren')
    expect(readAgentSound()).toBe(DEFAULT_AGENT_SOUND)
  })

  it('저장소가 던져도 읽기·쓰기 모두 앱을 막지 않는다', () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('blocked')
    })
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('blocked')
    })
    expect(readAgentSound()).toBe(DEFAULT_AGENT_SOUND)
    expect(() => writeAgentSound('chirp')).not.toThrow()
  })
})
