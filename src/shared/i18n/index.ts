// 화면 문구 사전 — 렌더러(어댑터 포함)와 shared 헬퍼가 쓴다. 문구는 문자열이거나 인자를 받는 함수다(조사·복수는 함수 안에서).
// 고르는 쪽: renderer `lib/i18n.ts`(useT·getT) — 어댑터가 Rust 의 실패 종류를 이 사전 문장으로 바꾼다. shared 의 헬퍼는 부르는 시점에 currentT().
import type { Language } from '../language'
import { ko } from './ko'

export type Messages = typeof ko

// 한국어만 처음부터 싣고 다른 언어는 쓸 때 받아 넣는다(renderer `lib/i18n.ts` showLanguage, 시험은 test-setup.ts)
const dictionaries: Partial<Record<Language, Messages>> = { ko }

export const addMessages = (lang: Language, dictionary: Messages): void => {
  dictionaries[lang] = dictionary
}

export const hasMessages = (lang: Language): boolean => dictionaries[lang] !== undefined

export const messages = (lang: Language): Messages => dictionaries[lang] ?? ko

// 이 프로세스(main 또는 창 하나)의 현재 언어 — main 은 setMainLanguage, renderer 는 applyLanguage 가 바꾼다.
// shared 헬퍼가 인자로 언어를 받지 않아도 같은 프로세스의 화면 언어를 따르게 한다.
let current: Language = 'ko'

export const setCurrentLanguage = (lang: Language): void => {
  current = lang
}

export const currentLanguage = (): Language => current

export const currentT = (): Messages => messages(current)
