// 로고 팔레트·크기 체계 — main.css 의 토큰 값을 읽어 계약으로 묶는다
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'

const css = readFileSync(join(__dirname, 'main.css'), 'utf8')

const block = (selector: string): string => {
  const at = css.indexOf(selector + ' {')
  if (at < 0) throw new Error('no block ' + selector)
  return css.slice(at, css.indexOf('\n}', at))
}

const tokenOf = (body: string, name: string): string => {
  const m = body.match(new RegExp('--' + name + ':\\s*([^;]+);'))
  if (!m) throw new Error('no token ' + name)
  return m[1]!.trim()
}

/** 바탕·글자·선·선택 면 — 무채색. 색은 주 색(Coral)·형광펜(Saffron)·상태에만 든다 */
const NEUTRAL = [
  'background',
  'foreground',
  'primary-foreground',
  'secondary',
  'secondary-foreground',
  'muted',
  'muted-foreground',
  'accent',
  'accent-foreground',
  'sidebar',
  'label',
  'border',
  'input-border',
  'elevated',
  'hairline',
  'well'
]

/** 로고 세 장의 색상(hue) — Coral 11~12 · Saffron 42 · Teal 177~178 */
const hueOf = (hsl: string): number => parseFloat(hsl.split(/\s+/)[0]!)

describe('무채색 바탕', () => {
  for (const selector of [':root', '.dark']) {
    it(selector + ' 의 바탕·글자·선·선택 면 토큰은 채도 0 이다', () => {
      const body = block(selector)
      for (const name of NEUTRAL) {
        const [, s] = tokenOf(body, name).split(/\s+/)
        expect(s, name).toBe('0%')
      }
    })
  }
})

describe('크기 체계', () => {
  it('본문 14 · UI 13 · 보조 11', () => {
    const theme = block('@theme inline')
    expect(tokenOf(theme, 'text-body')).toBe('0.875rem')
    expect(tokenOf(theme, 'text-callout')).toBe('0.8125rem')
    expect(tokenOf(theme, 'text-micro')).toBe('0.6875rem')
  })
})
const rgbOf = (hsl: string): number[] => {
  const [h, s, l] = hsl.split(/\s+/).map((v) => parseFloat(v)) as [number, number, number]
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

const contrast = (a: string, b: string): number => {
  const [hi, lo] = [luminance(rgbOf(a)), luminance(rgbOf(b))].sort((x, y) => y - x)
  return (hi! + 0.05) / (lo! + 0.05)
}

describe('로고 색', () => {
  for (const selector of [':root', '.dark']) {
    it(selector + ' 주 색·초점은 Coral, 형광펜은 Saffron, 오류는 Coral 과 갈리는 빨강이다', () => {
      const body = block(selector)
      for (const name of ['primary', 'primary-ink', 'focus-border']) {
        expect(Math.abs(hueOf(tokenOf(body, name)) - 11.5), name).toBeLessThanOrEqual(1.5)
      }
      expect(hueOf(tokenOf(body, 'highlight'))).toBe(42)
      // 오류가 주 색과 같은 Coral 이면 단추와 경고를 못 가른다 — 색상환에서 10 이상 떨어진 빨강
      const destructive = hueOf(tokenOf(body, 'destructive'))
      const gap = Math.min(Math.abs(destructive - 11.5), 360 - Math.abs(destructive - 11.5))
      expect(gap).toBeGreaterThanOrEqual(10)
      expect(destructive >= 350 || destructive <= 5, String(destructive)).toBe(true)
    })

    it(selector + ' 주 색 글자·단추가 AA 를 지킨다', () => {
      const body = block(selector)
      const prim = tokenOf(body, 'primary')
      expect(contrast(tokenOf(body, 'primary-foreground'), prim)).toBeGreaterThanOrEqual(4.5)
      for (const face of ['background', 'accent', 'elevated']) {
        expect(
          contrast(tokenOf(body, 'primary-ink'), tokenOf(body, face)),
          face
        ).toBeGreaterThanOrEqual(4.5)
      }
    })
  }
})

describe('어느 면에서도 읽힌다', () => {
  for (const selector of [':root', '.dark']) {
    // 보조 글자가 바탕·hover 면·떠 있는 면 위에서 AA 를 지킨다 — 색을 빼면 회색끼리 대비가 먼저 무너진다
    it.each(['background', 'accent', 'secondary', 'elevated'])(
      selector + ' 보조 글자는 %s 위에서 4.5:1 이상이다',
      (face) => {
        const body = block(selector)
        expect(
          contrast(tokenOf(body, 'muted-foreground'), tokenOf(body, face))
        ).toBeGreaterThanOrEqual(4.5)
      }
    )

    // 상태는 색으로 남는다 — 오류·경고·완료·바뀜·새로 생김을 회색으로 만들면 못 가른다
    it(selector + ' 상태색은 채도가 남아 있다', () => {
      const body = block(selector)
      for (const name of ['destructive', 'warning', 'success', 'changed', 'added']) {
        const [, s] = tokenOf(body, name).split(/\s+/)
        expect(parseFloat(s!), name).toBeGreaterThan(20)
      }
    })
  }
})

describe('링크 밑줄', () => {
  // 링크는 색만으로 가르지 않는다 — hover 에만 밑줄이면 문장 속 링크가 안 보인다(2026-12-08 UI 리뷰, WCAG 1.4.1)
  it('주 색 글자 링크는 늘 밑줄이다', () => {
    const at = css.indexOf('a.text-primary-ink {')
    expect(at).toBeGreaterThan(-1)
    expect(css.slice(at, css.indexOf('}', at))).toContain('text-decoration-line: underline')
  })
})
