// @vitest-environment jsdom
// 언어를 바꾸면 이미 그려진 화면이 다시 그려진다 — 컴포넌트는 구독하고, 컴포넌트 밖 헬퍼는 부르는 시점에 읽는다.
import { afterEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { applyLanguage, getT, useT } from './i18n'
import { en } from '../../../shared/i18n/en'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const roots: Root[] = []
afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
  applyLanguage('ko')
})

const Title = (): React.JSX.Element => <h1>{useT().appearance.title}</h1>

describe('renderer i18n', () => {
  it('언어를 바꾸면 이미 그려진 문구가 다시 그려지고 <html lang> 이 따라간다', () => {
    const host = document.body.appendChild(document.createElement('div'))
    const root = createRoot(host)
    roots.push(root)
    act(() => root.render(<Title />))
    expect(host.textContent).toBe('화면')
    act(() => applyLanguage('en'))
    expect(host.textContent).toBe('Appearance')
    expect(document.documentElement.lang).toBe('en')
  })

  it('컴포넌트 밖 헬퍼는 부르는 시점의 언어를 읽는다', () => {
    expect(getT().appearance.title).toBe('화면')
    applyLanguage('en')
    expect(getT().appearance.title).toBe('Appearance')
  })
})

describe('showLanguage — 영어 사전은 쓸 때 받는다', () => {
  // 사전을 아직 안 받은 새 모듈 — vitest 는 두 사전을 다 싣고 돈다(shared/i18n/test-setup.ts)
  const fresh = async (): Promise<typeof import('./i18n')> => {
    vi.resetModules()
    return import('./i18n')
  }

  it('받기 전에는 한국어 그대로, 받은 뒤에 바뀐다', async () => {
    const i18n = await fresh()
    let give: (dictionary: typeof en) => void = () => {}
    const shown = i18n.showLanguage('en', () => new Promise((resolve) => (give = resolve)))
    expect(i18n.getLanguage()).toBe('ko')
    expect(i18n.getT().appearance.title).toBe('화면')
    give(en)
    await shown
    expect(i18n.getLanguage()).toBe('en')
    expect(i18n.getT().appearance.title).toBe('Appearance')
    expect(document.documentElement.lang).toBe('en')
  })

  it('받는 사이 한국어로 되돌리면 늦게 온 영어가 덮지 않는다', async () => {
    const i18n = await fresh()
    let give: (dictionary: typeof en) => void = () => {}
    const shown = i18n.showLanguage('en', () => new Promise((resolve) => (give = resolve)))
    await i18n.showLanguage('ko')
    give(en)
    await shown
    expect(i18n.getLanguage()).toBe('ko')
  })

  it('못 받으면 거절하고 지금 언어를 둔다', async () => {
    const i18n = await fresh()
    await expect(i18n.showLanguage('en', () => Promise.reject(new Error('gone')))).rejects.toThrow(
      'gone'
    )
    expect(i18n.getLanguage()).toBe('ko')
  })

  it('기본 받기는 영어 사전이다', async () => {
    const i18n = await fresh()
    await i18n.showLanguage('en')
    expect(i18n.getT().appearance.title).toBe('Appearance')
  })
})
