// 옮긴 메서드 대조(AC-52) — Tauri 어댑터가 옮긴 메서드(index.ts PORTED)와 AppApi 전체를 견준다.
// 빠진 것은 웹 탭(s29)·Chromium 전용 3개뿐이어야 한다. 메서드를 옮기면 예외 목록에서 지운다 — 낡은 예외는 실패한다.
//
// AppApi 의 이름 목록은 런타임에 없다. `src/preload/index.ts` 의 `const api: AppApi = { … }` 를 읽는다:
// 그 객체는 AppApi 로 타입이 매여 있어(빠지면 typecheck 실패) 키가 곧 AppApi 의 전부이고, 최상위 키는 한 줄에 하나(2칸 들여쓰기)다.
// `interface AppApi` 는 도메인 파일 열두 개의 합이라 텍스트로 읽으면 깨지기 쉽다. preload 는 electron 을 import 하므로 실행하지 않고 읽기만 한다.
import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { PORTED } from './index'

const preload = readFileSync(new URL('../../../../preload/index.ts', import.meta.url), 'utf8')

/** `const api: AppApi = {` 에서 첫 닫는 `}` (줄 맨 앞)까지의 최상위 키 */
const appApiNames = (): string[] => {
  const start = preload.indexOf('const api: AppApi = {')
  expect(start, 'preload 에 const api: AppApi 가 있다').toBeGreaterThan(-1)
  const end = preload.indexOf('\n}\n', start)
  const body = preload.slice(start, end)
  // `foo: …`·`foo(…)` 와 단축 속성 `foo,` 모두
  return [...body.matchAll(/^ {2}([A-Za-z]\w*)\s*(?:[:(]|,?$)/gm)].map((m) => m[1]!)
}

/** 웹 탭(플랜 s29)이 옮길 메서드 — Electron 의 WebContentsView 를 쓰는 것들 */
const WEB_TAB = [
  'webEnsure',
  'webNavigate',
  'webSetBounds',
  'webClose',
  'webBack',
  'webForward',
  'webReload',
  'webStop',
  'webClip',
  'webCapture',
  'onWebState',
  'onWebOpenRequest',
  'onWebShortcut'
]

/** Chromium 전용 — Tauri(웹뷰)에는 대응이 없다 */
const CHROMIUM_ONLY = ['getProcessMetrics', 'startTrace', 'stopTrace']

const EXPECTED_MISSING = [...WEB_TAB, ...CHROMIUM_ONLY].sort()

describe('옮긴 메서드 대조', () => {
  const all = appApiNames()
  const ported = new Set(Object.keys(PORTED))

  it('AppApi 이름을 읽었다 — 목록이 비거나 줄어들면 읽는 규칙이 깨진 것이다', () => {
    expect(all.length).toBeGreaterThan(150)
    expect(new Set(all).size).toBe(all.length)
  })

  it('빠진 메서드는 웹 탭·Chromium 전용 3개뿐이다', () => {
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
