import { describe, expect, it } from 'vitest'
import { localeOf, normalizeLanguage } from './language'

describe('language', () => {
  it('settings.json·renderer 입력을 믿지 않는다 — 모르는 값은 한국어', () => {
    expect(normalizeLanguage('en')).toBe('en')
    expect(normalizeLanguage('EN')).toBe('ko')
    expect(normalizeLanguage(undefined)).toBe('ko')
  })

  it('날짜·숫자 로캘을 언어에서 고른다', () => {
    expect(localeOf('ko')).toBe('ko-KR')
    expect(localeOf('en')).toBe('en-US')
  })
})
