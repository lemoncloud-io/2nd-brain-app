// 입력칸 아래 맨 끝 줄 — 엔진·모델(옆에 생각 깊이 자리) · 묻는 방식 · 사용량 고리. 그 아래에 AI 연결 줄이 있다.
// 단추 셋의 메뉴·카드 몸통은 눌러야 뜨는 것이라 첫 화면 묶음 밖에서 받는다(받는 동안은 빈 자리, 못 받으면 다시 불러오기 단추).
// 연결 줄(ChatEngineLine)은 첫 화면 몫이다 — 설치·로그인 상태가 첫 화면에 보여야 한다.
import { lazyMenuBody } from '../../components/lazy-menu-body'
import { ChatEngineLine } from './chat-engine-line'
import type { ChatSession } from './use-chat-session'

export const ChatBottomMenus = lazyMenuBody<{
  chat: ChatSession
  onCompactAsk: (open: boolean) => void
}>(() => import('./chat-bottom-menus').then((m) => m.ChatBottomMenus), 'ml-auto')

export const ChatBottomLine = ({
  chat,
  onCompactAsk
}: {
  chat: ChatSession
  onCompactAsk: (open: boolean) => void
}): React.JSX.Element => (
  <div className="mt-1 flex min-w-0 flex-col gap-0.5 px-0.5">
    {/* 단추 줄은 받는 동안에도 한 줄 높이를 지킨다 — 입력칸이 아래로 튀지 않게 */}
    <div className="flex min-h-7 min-w-0">
      <ChatBottomMenus chat={chat} onCompactAsk={onCompactAsk} />
    </div>
    <div className="flex min-w-0 items-center">
      <ChatEngineLine />
    </div>
  </div>
)
