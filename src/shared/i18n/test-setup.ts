// vitest 는 두 사전을 다 싣고 돈다 — 앱은 영어를 쓸 때 받지만(renderer lib/i18n.ts) 시험은 messages('en') 을 바로 부른다.
import { addMessages } from './index'
import { en } from './en'

addMessages('en', en)

// Radix 팝오버·메뉴·대화상자는 크기 관찰자를 쓰는데 jsdom 에는 없다 — 아무것도 관찰하지 않는 껍데기를 한 번 깐다.
// 자기 것을 까는 시험(web-view)은 덮어써도 된다. node 환경(window 없음)에는 깔지 않는다.
class FakeResizeObserver {
  observe = (): void => undefined
  unobserve = (): void => undefined
  disconnect = (): void => undefined
}
if (typeof window !== 'undefined') {
  ;(globalThis as { ResizeObserver?: unknown }).ResizeObserver ??= FakeResizeObserver
}
