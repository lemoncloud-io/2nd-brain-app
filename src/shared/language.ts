// 화면 언어 — settings.json 단일 출처. 첫 페인트 언어는 테마처럼 Rust 가 부팅 값(`window.__DOKI_BOOT__`)으로 넘긴다.
export const LANGUAGES = ['ko', 'en'] as const
export type Language = (typeof LANGUAGES)[number]

/** 언어 이름은 그 언어로 쓴다 — 어느 언어 화면에서든 자기 말을 찾을 수 있게 */
export const LANGUAGE_NAMES: Record<Language, string> = {
  ko: '한국어', // ui-hangul-ignore: 언어 이름은 그 언어로 쓴다
  en: 'English'
}

export const normalizeLanguage = (raw: unknown): Language =>
  LANGUAGES.find((lang) => lang === raw) ?? 'ko'

/** 날짜·숫자 포맷 로캘 */
export const localeOf = (lang: Language): string => (lang === 'en' ? 'en-US' : 'ko-KR')
