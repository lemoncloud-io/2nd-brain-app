import { ChatContext } from './chat-context'
import { useAgentSound } from './use-agent-sound'
import { useChatSession } from './use-chat-session'

export const ChatProvider = ({ children }: { children: React.ReactNode }): React.JSX.Element => {
  const session = useChatSession()
  // 답이 끝나면 고른 소리 — 세션은 앱에 하나라 여기서 한 번만 듣는다
  useAgentSound(session.answerDone)
  return <ChatContext.Provider value={session}>{children}</ChatContext.Provider>
}
