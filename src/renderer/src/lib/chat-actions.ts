// 대화에서 이어지는 다음 행동 — 답 아래 카드로 뜬다.
//
// 채팅 엔진은 볼트를 읽기만 한다(crates/doki-chat/src/prompts.rs) — 파일을 만들거나 승인할 수 없다.
// 그래서 "정리해줘" 를 말로만 답하고 끝나는 대신, 그 일을 실제로 하는 버튼을 답 옆에 붙인다.
// 판정은 사용자가 쓴 말로만 한다: 답 본문으로 고르면 AI 가 예시로 쓴 낱말에 걸린다.
import { getT } from './i18n'

export type ChatActionId = 'ingest' | 'review' | 'lint' | 'clip' | 'graph' | 'open'

/** `rel` 은 `open` 만 든다 — 질문에 적힌 보관함 문서 */
export type ChatAction = { id: ChatActionId; label: string; rel?: string }

type RuleId = Exclude<ChatActionId, 'open'>

// 질문은 두 언어 어느 쪽으로도 올 수 있다 — 화면 언어와 상관없이 둘 다 본다
const RULES: { id: RuleId; pattern: RegExp }[] = [
  {
    id: 'ingest',
    pattern:
      /위키화|위키로|페이지로 만들|정리해|정리 해|요약해서 넣|문서로 만들|클리핑|wikify|into (?:the |a )?wiki|organi[sz]e|into (?:a )?page|clippings?/i
  },
  {
    id: 'review',
    pattern:
      /승인|검토 기다|넣을 게|확인해야 할 페이지|대기 중인 페이지|approv|waiting (?:for|to) review|pages? to (?:check|review)/i
  },
  {
    id: 'lint',
    pattern:
      /점검|이상한 (?:데|곳)|잘못된 (?:곳|링크)|모순|끊긴 링크|빠진 페이지|\bcheck (?:the )?(?:wiki|library)|broken links?|contradict|missing pages?/i
  },
  {
    id: 'clip',
    pattern:
      /자료 넣|파일 넣|추가하고 싶|올리고 싶|넣고 싶|add (?:a |some )?(?:sources?|files?)|upload/i
  },
  {
    // doki 템플릿의 "연결 그래프 보여줘" — 앱에서는 지식 관리의 그래프가 그 자리다
    id: 'graph',
    pattern: /그래프|지도로|연결.{0,8}보여|\bgraph\b|link map/i
  }
]

// "뷰어로 보여줘 wiki/INDEX.md" — 질문에 보관함 문서 경로와 보여 달라는 말이 함께 있으면 그 문서를 여는 카드
const SHOW = /보여|열어|뷰어|\b(?:show|open|view)\b/i
const DOC_PATH = /(?:^|[\s`'"(])((?:[^\s`'"()]+\/)*[^\s`'"()/]+\.md)\b/i

/** 질문에서 이어질 행동 — 없으면 빈 묶음. 한 번에 최대 2개만 권한다. 문서 열기가 맨 앞이다(가장 구체적이다) */
export const suggestActions = (question: string): ChatAction[] => {
  const t = getT()
  const rel = SHOW.test(question) ? question.match(DOC_PATH)?.[1].replace(/^\.\//, '') : undefined
  const open: ChatAction[] = rel ? [{ id: 'open', label: t.chatActions.open, rel }] : []
  const rules: ChatAction[] = RULES.filter((rule) => rule.pattern.test(question)).map(({ id }) => ({
    id,
    label: t.chatActions[id]
  }))
  return [...open, ...rules].slice(0, 2)
}
