import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { markTourSeen, tourSeen } from './tour-seen'

// 유닛 테스트는 node 환경이라 localStorage 가 없다 — 렌더러가 보는 것과 같은 모양을 끼운다
const memoryStorage = (): Pick<Storage, 'getItem' | 'setItem'> => {
  const map = new Map<string, string>()
  return {
    getItem: (key) => map.get(key) ?? null,
    setItem: (key, value) => void map.set(key, value)
  }
}

beforeEach(() => vi.stubGlobal('localStorage', memoryStorage()))
afterEach(() => vi.unstubAllGlobals())

describe('tourSeen', () => {
  it('기록하기 전에는 false, 기록한 뒤에는 true', () => {
    expect(tourSeen()).toBe(false)
    markTourSeen()
    expect(tourSeen()).toBe(true)
  })

  // 저장소가 막힌 곳에서 봤다고 못 적으면 준비할 때마다 투어가 뜬다
  it('저장소가 던지면 봤다고 친다', () => {
    vi.stubGlobal('localStorage', {
      getItem: () => {
        throw new Error('blocked')
      },
      setItem: () => {
        throw new Error('blocked')
      }
    })
    expect(() => markTourSeen()).not.toThrow()
    expect(tourSeen()).toBe(true)
  })
})
