import { describe, expect, it } from 'vitest'
import {
  MAX_QUOTE,
  QUOTE_LABEL,
  composeQuoted,
  quoteLabel,
  splitQuoted,
  titleOfQuestion
} from './chat-quote'

describe('고른 글 인용', () => {
  it('질문 앞 인용 블록으로 싣고 다시 떼어 내면 같은 글·출처·질문이다', () => {
    const text = composeQuoted({ text: '첫 줄\n둘째 줄', rel: 'wiki/a.md' }, '무슨 뜻이야?')
    // 질문이 앞 — 대화 제목이 질문으로 지어진다
    expect(text).toBe('무슨 뜻이야?\n\n> 첫 줄\n> 둘째 줄\n> — doki: wiki/a.md')
    expect(splitQuoted(text)).toEqual({
      quote: { text: '첫 줄\n둘째 줄', rel: 'wiki/a.md' },
      question: '무슨 뜻이야?'
    })
  })

  it('인용이 없는 질문은 그대로다', () => {
    expect(splitQuoted('그냥 질문')).toEqual({ quote: null, question: '그냥 질문' })
  })

  // 사람이 쓰거나 붙인 인용은 앱의 표지가 없다 — 칩으로 갈라 글을 고쳐 쓰지 않는다
  it('표지 없는 사람의 인용은 칩이 아니라 그대로 글이다', () => {
    const mail = '이거 정리해줘\n\n> 지난주 회의에서\n> — 김 팀장'
    expect(splitQuoted(mail)).toEqual({ quote: null, question: mail })
  })

  it('출처 없는 고른 글도 표지로 알아보고, 마지막 줄이 줄표여도 글로 남는다', () => {
    const text = composeQuoted({ text: '본문\n— 서명', rel: null }, '뭐야')
    expect(splitQuoted(text)).toEqual({
      quote: { text: '본문\n— 서명', rel: null },
      question: '뭐야'
    })
  })

  // 아주 긴 선택이 칩·말풍선을 넘쳐 입력칸을 밀지 않게
  it('아주 긴 선택은 싣는 글도 칩 글도 줄인다', () => {
    const long = '가'.repeat(MAX_QUOTE + 500)
    const sent = splitQuoted(composeQuoted({ text: long, rel: null }, '요약해')).quote!.text
    expect(sent.length).toBe(MAX_QUOTE + 1)
    expect(sent.endsWith('…')).toBe(true)
    expect(quoteLabel(long).length).toBe(QUOTE_LABEL + 1)
    expect(quoteLabel('여러\n\n줄  글')).toBe('여러 줄 글')
  })

  // main 은 질문 글 앞 40자로 제목을 짓는다 — 짧은 질문이면 인용이 딸려 와 잘린 표지까지 보였다(2026-12-08 UI 리뷰)
  it('대화 제목에서 인용 꼬리를 뗀다', () => {
    const sent = composeQuoted(
      { text: '웹 e2e 가 여는 위키 페이지.', rel: 'wiki/keep-page.md' },
      '쉽게 설명해줘'
    )
    expect(titleOfQuestion(sent.slice(0, 40))).toBe('쉽게 설명해줘')
    expect(titleOfQuestion('그냥 질문')).toBe('그냥 질문')
  })

  // `.` 은 \r·U+2028·U+2029 를 못 넘는다 — 그런 글자가 든 고른 글도 칩으로 떼어 낸다
  it('줄 끝 문자가 섞인 고른 글도 인용으로 뗀다', () => {
    for (const text of ['한 줄\r끝', '둘\u2028셋', '넷\u2029다섯']) {
      const sent = composeQuoted({ text, rel: null }, '설명해')
      const back = splitQuoted(sent)
      expect(back.question, JSON.stringify(text)).toBe('설명해')
      expect(back.quote?.text).toBe(text)
    }
  })
})
