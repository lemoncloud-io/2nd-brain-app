// 입력 상자 밖 맨 아래 — 엔진·모델 · 묻는 방식 · 사용량 고리(Onlook 레퍼런스), 그 아래 AI 연결 줄.
// 단추 셋의 메뉴·카드 몸통은 눌러야 뜨는 것이라 첫 화면 묶음 밖에서 받는다(받는 동안은 빈 자리, 못 받으면 다시 불러오기 단추).
// 연결 줄(ChatEngineLine)은 첫 화면 몫이다 — 설치·로그인 상태가 첫 화면에 보여야 한다.
import { lazyPart, type PartFailure } from '../../components/lazy-part'
import { RetryPartButton } from '../../components/retry-part-button'
import { ChatEngineLine } from './chat-engine-line'
import type { ChatSession } from './use-chat-session'

const Nothing = (): null => null
export const ChatBottomMenus = lazyPart<{
  chat: ChatSession
  onCompactAsk: (open: boolean) => void
}>(
  () => import('./chat-bottom-menus').then((m) => m.ChatBottomMenus),
  Nothing,
  // 못 받으면 말없이 사라지지 않게 — 그 자리에 다시 불러오기 단추
  ({ onRetry }: PartFailure) => <RetryPartButton onRetry={onRetry} className="ml-auto" />
)

export const ChatBottomLine = ({
  chat,
  onCompactAsk
}: {
  chat: ChatSession
  onCompactAsk: (open: boolean) => void
}): React.JSX.Element => (
  <div className="mt-1 flex min-w-0 flex-col gap-0.5 px-0.5">
    {/* 단추 줄은 받는 동안에도 한 줄 높이를 지킨다 — 입력칸이 아래로 튀지 않게 */}
    <div className="flex min-h-6 min-w-0">
      <ChatBottomMenus chat={chat} onCompactAsk={onCompactAsk} />
    </div>
    <div className="flex min-w-0 items-center">
      <ChatEngineLine />
    </div>
  </div>
)
