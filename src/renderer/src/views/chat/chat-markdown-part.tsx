// 채팅 답 본문 — 마크다운·수식 묶음은 첫 답을 그릴 때 받는다.
import { lazyPart } from '../../components/lazy-part'
import type { ChatMarkdownProps } from '../../lib/chat-markdown'

/** 묶음을 받는 동안, 그리고 못 받았을 때 — 글자는 바로 보인다(못 받아도 답 글이 사라지지 않는다) */
const PlainAnswer = ({ text }: ChatMarkdownProps): React.JSX.Element => (
  <p className="prose-wiki prose-compact min-w-0 whitespace-pre-wrap">{text}</p>
)

// 못 받은 말풍선은 평문으로 남고, 다음 답은 새로 받아 본다(lazyPart)
export const ChatMarkdown = lazyPart(
  () => import('../../lib/chat-markdown').then((m) => m.ChatMarkdown),
  PlainAnswer,
  PlainAnswer
)
