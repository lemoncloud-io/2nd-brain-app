// 채팅 답 본문 — 마크다운·수식 묶음은 첫 답을 그릴 때 받는다.
import { lazyPart } from '../../components/lazy-part'
import type { ChatMarkdownProps } from '../../lib/chat-markdown'

/** 묶음을 받는 동안 — 글자는 바로 보인다 */
const PlainAnswer = ({ text }: ChatMarkdownProps): React.JSX.Element => (
  <p className="prose-wiki prose-compact min-w-0 whitespace-pre-wrap">{text}</p>
)

export const ChatMarkdown = lazyPart(
  () => import('../../lib/chat-markdown').then((m) => m.ChatMarkdown),
  PlainAnswer
)
