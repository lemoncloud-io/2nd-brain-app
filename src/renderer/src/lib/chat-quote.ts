// 문서에서 고른 글을 채팅 질문에 싣는 꼴(2026-12-08 Onlook 레퍼런스 — 고른 글 칩).
// IPC 를 바꾸지 않는다: 질문 글 뒤에 markdown 인용 블록으로 싣고, 화면은 그 블록을 칩으로 다시 그린다.
// 대화 파일에도 그 꼴로 남아 다시 열어도 칩이 선다.

export type ChatQuote = { text: string; rel: string | null }

/** 질문에 싣는 고른 글의 최대 글자 수 — 넘으면 자르고 … 를 단다(문서 하나를 통째 고른 경우) */
export const MAX_QUOTE = 2000
/** 칩에 보이는 글자 수 — 넘으면 줄인다(전체는 칩 설명에) */
export const QUOTE_LABEL = 60

const clip = (text: string, max: number): string =>
  text.length > max ? text.slice(0, max).trimEnd() + '…' : text

/** 칩 글 — 줄바꿈은 한 칸으로, 길면 줄인다 */
export const quoteLabel = (text: string): string =>
  clip(text.replace(/\s+/g, ' ').trim(), QUOTE_LABEL)

/** 칩 설명(마우스를 올리면) — 출처 문서와 고른 글 앞부분 */
export const quoteTitle = (quote: ChatQuote): string =>
  quote.rel ? `${quote.rel}\n${quote.text.slice(0, 300)}` : quote.text.slice(0, 300)

/**
 * 인용 블록 끝의 표지 줄 — 앱이 실은 인용만 칩으로 다시 그린다. 사람이 쓰거나 붙인 `>` 인용은 표지가 없어 그대로 글이다.
 * 출처 문서가 있으면 `> — doki: 경로`, 없으면 `> — doki`(AI 에는 "이 글의 출처" 로 읽힌다)
 */
const MARK = /^— doki(?:: (.+))?$/

/**
 * 질문 + 빈 줄 + 인용 블록(끝 줄 표지). 질문이 앞이다 — 대화 제목은 main 이 질문 글 앞부분으로 짓는다(2026-12-08 UI 리뷰:
 * 인용이 앞이면 목록·머리 제목이 "> …" 로 남았다)
 */
export const composeQuoted = (quote: ChatQuote, question: string): string => {
  const lines = clip(quote.text.trim(), MAX_QUOTE).split('\n')
  const mark = quote.rel ? `— doki: ${quote.rel}` : '— doki'
  return `${question}\n\n${[...lines, mark].map((l) => `> ${l}`).join('\n')}`
}

/** 끝 인용 블록을 칩 몫으로 떼어 낸다 — 표지 줄로 끝나고 앞에 질문이 있을 때만 */
export const splitQuoted = (text: string): { quote: ChatQuote | null; question: string } => {
  const match = /^([\s\S]+?)\n\n((?:> [^\n]*(?:\n|$))+)$/.exec(text)
  if (!match) return { quote: null, question: text }
  const lines = match[2]!
    .trimEnd()
    .split('\n')
    .map((l) => l.slice(2))
  const mark = MARK.exec(lines.at(-1) ?? '')
  if (!mark) return { quote: null, question: text }
  return {
    quote: { text: lines.slice(0, -1).join('\n'), rel: mark[1] ?? null },
    question: match[1]!
  }
}

/** 첫 질문으로 지은 대화 제목에서 인용 꼬리(빈 줄 뒤 `>` 줄)를 뗀다 — 잘린 제목이라 표지까지 안 올 수 있어 빈 줄+`>` 로 가른다 */
export const titleOfQuestion = (title: string): string => {
  const cut = title.search(/\n\s*\n> /)
  return cut > 0 ? title.slice(0, cut).trimEnd() : title
}
