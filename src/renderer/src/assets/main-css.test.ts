// main.css 읽기 본문 토큰 — 위키 리더·자료 미리보기·채팅 답이 같이 쓴다.
// 타입 스케일(7단계)과 포커스 링(focus-ring)의 정본은 DESIGN.md § 토큰이다.
import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'

const css = readFileSync(new URL('./main.css', import.meta.url), 'utf8')

const ruleOf = (selector: string): string => {
  const at = css.indexOf(selector)
  expect(at, `${selector} 규칙이 main.css에 있다`).toBeGreaterThan(-1)
  const open = css.indexOf('{', at)
  const close = css.indexOf('}', open)
  return css.slice(open + 1, close)
}

describe('prose-wiki 토큰', () => {
  it('h2는 18px(text-title)이다 — 20px은 스케일 밖이다', () => {
    expect(ruleOf('.prose-wiki h2')).toContain('font-size: 1.125em')
  })

  it('위키 링크 포커스는 focus-ring과 같은 2px 링이다 — 브라우저 기본 윤곽 밖이다', () => {
    const rule = ruleOf('.prose-wiki a:focus-visible')
    expect(rule).toContain('hsl(var(--primary-ink))')
    expect(rule).toContain('0 0 0 4px')
  })

  it('리더 체크박스는 편집기와 같은 24px 히트·2px 링이다', () => {
    const rule = ruleOf('.prose-wiki .wiki-task-box')
    expect(rule).toContain('padding: 5px')
    const focus = ruleOf('.prose-wiki .wiki-task-box:focus-visible')
    expect(focus).toContain('hsl(var(--primary-ink))')
    expect(focus).toContain('0 0 0 4px')
  })

  it('접은 속성 칩 포커스는 2px 링이다 — 브라우저 기본 1px 밖이다', () => {
    const focus = ruleOf('.live-preview .cm-lp-props:focus-visible')
    expect(focus).toContain('hsl(var(--primary-ink))')
    expect(focus).toContain('0 0 0 4px')
  })
})

/** :root(밝은 면) 블록의 `--name: H S% L%` 성분 */
const lightVar = (name: string): [number, number, number] => {
  const root = css.slice(css.indexOf(':root {'), css.indexOf('}', css.indexOf(':root {')))
  const m = root.match(new RegExp(`--${name}: (\\d+) (\\d+)% (\\d+)%`))
  expect(m, `--${name} 가 :root 에 있다`).not.toBeNull()
  return [Number(m![1]), Number(m![2]), Number(m![3])]
}

const hslToRgb = ([h, s, l]: [number, number, number]): number[] => {
  const a = (s / 100) * Math.min(l / 100, 1 - l / 100)
  const f = (n: number): number => {
    const k = (n + h / 30) % 12
    return Math.round((l / 100 - a * Math.max(-1, Math.min(k - 3, 9 - k, 1))) * 255)
  }
  return [f(0), f(8), f(4)]
}

const luminance = (rgb: number[]): number => {
  const [r, g, b] = rgb.map((v) => {
    const c = v / 255
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4
  })
  return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!
}

const contrast = (a: number[], b: number[]): number => {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x)
  return (hi! + 0.05) / (lo! + 0.05)
}

describe('강조 면 위 Saffron 글자(primary-ink)', () => {
  // 2026-12-07 UI 리뷰 #4 — 자료·점검 탭의 강조 면(#E8DABC·#E4DED2) 위에서 #8A5A00 이 4.3–4.4:1 이었다
  it.each([
    ['바탕(background)', hslToRgb(lightVar('background'))],
    ['강조 면(accent)', hslToRgb(lightVar('accent'))],
    ['강조 면(secondary)', hslToRgb(lightVar('secondary'))],
    ['리뷰가 잰 강조 면 #E8DABC', [0xe8, 0xda, 0xbc]]
  ])('%s 위에서 4.5:1 이상이다', (_name, bg) => {
    expect(contrast(hslToRgb(lightVar('primary-ink')), bg)).toBeGreaterThanOrEqual(4.5)
  })
})

describe('움직임 줄이기', () => {
  const reduced = css.slice(css.indexOf('@media (prefers-reduced-motion: reduce)'))

  // 2026-12-07 UI 리뷰 #10 — 전 전환을 0.01ms 로 꺼서 상태 변화 신호까지 사라졌다
  it('전환 길이를 통째로 끄지 않는다 — 색·투명도 전환은 남는다', () => {
    const all = ruleOf('@media (prefers-reduced-motion: reduce)')
    expect(all).not.toContain('transition-duration')
    expect(all).toMatch(/transition-property:[^;]*opacity/)
    expect(all).not.toMatch(/transition-property:[^;]*transform/)
  })

  it('누름 축소(tactile)는 뺀다', () => {
    expect(reduced).toMatch(/\.tactile:active \{\s*transform: none !important;/)
  })
})
