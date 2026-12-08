// 흑백 팔레트·크기 체계(Onlook 레퍼런스) — main.css 의 토큰 값을 읽어 계약으로 묶는다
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

/** 화면 면·글자·선 — 상태(오류·경고·완료·바뀜·새로)만 색을 쓴다 */
const NEUTRAL = [
  'background',
  'foreground',
  'primary',
  'primary-foreground',
  'primary-ink',
  'secondary',
  'muted',
  'muted-foreground',
  'accent',
  'sidebar',
  'label',
  'border',
  'input-border',
  'focus-border',
  'elevated',
  'hairline',
  'well'
]

describe('흑백 팔레트', () => {
  for (const selector of [':root', '.dark']) {
    it(selector + ' 의 면·글자·선 토큰은 채도 0 이다', () => {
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

describe('흑백에서도 읽힌다', () => {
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

describe('흑백 링크', () => {
  // 색이 없으니 링크는 밑줄로 갈린다 — hover 에만 밑줄이면 문장 속 링크가 안 보인다(2026-12-08 UI 리뷰)
  it('주 색 글자 링크는 늘 밑줄이다', () => {
    const at = css.indexOf('a.text-primary-ink {')
    expect(at).toBeGreaterThan(-1)
    expect(css.slice(at, css.indexOf('}', at))).toContain('text-decoration-line: underline')
  })
})
