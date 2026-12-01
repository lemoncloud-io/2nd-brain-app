// 옮긴 메서드 대조(AC-52) — Tauri 어댑터가 옮긴 메서드(index.ts PORTED)와 AppApi 전체를 견준다.
// 빠진 것은 Chromium 전용 3개뿐이어야 한다. 메서드를 옮기면 예외 목록에서 지운다 — 낡은 예외는 실패한다.
//
// AppApi 의 이름 목록은 app-api-names.ts 가 들고 있다 — `Record<keyof AppApi, true>` 라 AppApi 와 typecheck 로 맞물린다.
import { describe, expect, it } from 'vitest'
import { APP_API_NAMES } from './app-api-names'
import { PORTED } from './index'

const appApiNames = (): string[] => Object.keys(APP_API_NAMES)

/** Chromium 전용 — Tauri(웹뷰)에는 대응이 없다 */
const CHROMIUM_ONLY = ['getProcessMetrics', 'startTrace', 'stopTrace']

const EXPECTED_MISSING = [...CHROMIUM_ONLY].sort()

describe('옮긴 메서드 대조', () => {
  const all = appApiNames()
  const ported = new Set(Object.keys(PORTED))

  it('AppApi 이름을 읽었다 — 목록이 비거나 줄어들면 읽는 규칙이 깨진 것이다', () => {
    expect(all.length).toBeGreaterThan(150)
    expect(new Set(all).size).toBe(all.length)
  })

  it('빠진 메서드는 Chromium 전용 3개뿐이다', () => {
    const missing = all.filter((name) => !ported.has(name)).sort()
    expect(missing).toEqual(EXPECTED_MISSING)
  })

  it('예외 목록은 실제로 AppApi 에 있고 아직 옮기지 않은 것만 든다', () => {
    for (const name of EXPECTED_MISSING) {
      expect(all, `${name} 은 AppApi 에 있다`).toContain(name)
      expect(ported.has(name), `${name} 은 이미 옮겼다 — 예외에서 지운다`).toBe(false)
    }
  })

  it('옮긴 이름은 모두 AppApi 에 있다 — 오타·옛 이름이 PORTED 에 남지 않는다', () => {
    const known = new Set(all)
    expect([...ported].filter((name) => !known.has(name))).toEqual([])
  })
})
