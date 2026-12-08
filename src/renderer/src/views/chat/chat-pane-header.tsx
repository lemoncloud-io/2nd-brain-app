// 채팅 칸 머리 — Onlook 레퍼런스대로 왼쪽 종(답 끝 소리)·가운데 탭 아이콘·오른쪽 새 대화 "+"(떠 있으면 접기 단추도).
// 탭(채팅·위키 초안·참고·기록)은 글자 띠가 아니라 아이콘 단추다 — 이름은 aria-label·툴팁, 진행 점은 아이콘에 붙는다.
// 창이 좁아 채팅 칸이 문서 위에 뜨면 도구 막대의 채팅 토글이 pane에 덮여 마우스로 못 누른다 —
// 그때 머리글의 접기 단추가 닫는 길이다. 자리잡힌 채팅은 토글이 맡으므로 단추를 두지 않는다.
import { useContext, useEffect, useState } from 'react'
import {
  Bell,
  BellOff,
  BookOpen,
  FilePenLine,
  History,
  MessageSquare,
  PanelRightClose,
  Plus,
  type LucideIcon
} from 'lucide-react'
import { Button } from '../../components/ui/button'
import { lazyPart, type PartFailure } from '../../components/lazy-part'
import { cn } from '../../lib/utils'
import { useWorkbench, type ChatTab } from '../../store/workbench'
import { useReviewDecisions } from '../../store/review-decisions'
import { ChatContext } from './chat-context'
import { visibleChatTabs } from './chat-tabs'
import { useT } from '../../lib/i18n'
import { readAgentSound } from '../../lib/agent-sound-pref'

// 소리 대화상자는 종을 눌러야 뜬다 — 첫 화면 밖에서 받는다. 받는 동안은 아무것도 그리지 않는다.
// 못 받으면(업데이트로 파일이 바뀐 직후·디스크 오류) 열림 표시를 내린다 — tour-failed.tsx 와 같다: 그대로 두면 종을 다시 눌러도
// 열려 있는 줄 알고 아무 일이 없다. 내려 두면 다음 누름이 다시 받는다(못 받은 일은 lazyPart 경계가 기록한다)
const Nothing = (): null => null
const SoundFailed = ({ onClose }: { onClose: () => void } & Partial<PartFailure>): null => {
  useEffect(() => onClose(), [onClose])
  return null
}
const AgentSoundDialog = lazyPart<{ onClose: () => void }>(
  () => import('../../components/agent-sound').then((m) => m.AgentSoundDialog),
  Nothing,
  SoundFailed
)

const TAB_ICON: Record<ChatTab, LucideIcon> = {
  chat: MessageSquare,
  peek: BookOpen,
  ingest: FilePenLine,
  history: History
}

export const ChatPaneHeader = ({
  floating,
  ingestRunning
}: {
  /** 채팅 칸이 문서 위에 떠 있다 — 도구 막대 토글이 덮여 이 머리글 단추가 닫는다 */
  floating: boolean
  /** 위키화가 도는 중 — 탭의 진행 점. 다른 탭에 있어도 돌고 있다는 것이 보여야 한다 */
  ingestRunning: boolean
}): React.JSX.Element => {
  const t = useT()
  const chatTab = useWorkbench((s) => s.chatTab)
  const hasPeek = useWorkbench((s) => s.peek !== null)
  const tabs = visibleChatTabs({ chatTab, hasPeek })
  // 승인 목록에서 연 초안이면 근거가 아니라 넣기 전에 읽는 칸이다 — 이름을 따로 부른다
  const peekRel = useWorkbench((s) => s.peek?.rel ?? null)
  const readingDraft = useReviewDecisions((s) => s.pages.some((p) => p.path === peekRel))
  const openChat = useWorkbench((s) => s.openChat)
  const toggleChat = useWorkbench((s) => s.toggleChat)
  const askChat = useWorkbench((s) => s.askChat)
  // 다른 탭에 있는 동안 답이 오고 있거나, 와서 아직 안 봤다 — 채팅 탭에 점을 단다.
  // 머리글만 따로 그리는 자리(테스트)에는 세션이 없다 — 그때는 점이 없고 새 대화는 잠긴다
  const chat = useContext(ChatContext)
  const answering = chat?.running ?? false
  const [seenRunning, setSeenRunning] = useState(answering)
  const [unseen, setUnseen] = useState(false)
  const [soundOpen, setSoundOpen] = useState(false)
  // 종이 소리 켜짐/꺼짐을 보인다 — 대화상자를 닫을 때(저장했을 수 있다) 다시 읽는다
  const [soundOn, setSoundOn] = useState(() => readAgentSound() !== 'off')
  if (seenRunning !== answering) {
    setSeenRunning(answering)
    if (!answering && chatTab !== 'chat') setUnseen(true)
  }
  if (unseen && chatTab === 'chat') setUnseen(false)
  // 점의 종류는 코드 값으로 가른다 — 화면 글자로 가르면 언어가 바뀔 때 깜빡임이 틀린다
  const dot = (id: ChatTab): 'running' | 'answering' | 'unseen' | null =>
    id === 'ingest' && ingestRunning
      ? 'running'
      : id === 'chat' && chatTab !== 'chat' && answering
        ? 'answering'
        : id === 'chat' && unseen
          ? 'unseen'
          : null
  return (
    <div className="flex h-13 shrink-0 items-center gap-1 border-b border-hairline px-2">
      <Button
        variant="ghost"
        size="icon"
        aria-label={soundOn ? t.chatView.bellOn : t.chatView.bellOff}
        title={soundOn ? t.chatView.bellOn : t.chatView.bellOff}
        data-testid="chat-bell"
        data-sound={soundOn ? 'on' : 'off'}
        onClick={() => setSoundOpen(true)}
        className="size-8 shrink-0 text-muted-foreground"
      >
        {soundOn ? <Bell aria-hidden /> : <BellOff aria-hidden />}
      </Button>
      {soundOpen && (
        <AgentSoundDialog
          onClose={() => {
            setSoundOpen(false)
            setSoundOn(readAgentSound() !== 'off')
          }}
        />
      )}
      <div
        role="tablist"
        aria-label={t.chatView.tabsLabel}
        className="scrollbar-none mx-auto flex min-w-0 gap-0.5 overflow-x-auto rounded-md bg-accent p-0.5"
        onKeyDown={(e) => {
          if (e.key === 'Home' || e.key === 'End') {
            e.preventDefault()
            const next = tabs[e.key === 'Home' ? 0 : tabs.length - 1]
            openChat(next.id)
            document.getElementById(`chat-tab-${next.id}`)?.focus()
            return
          }
          const step = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0
          if (step === 0) return
          e.preventDefault()
          const at = tabs.findIndex((t) => t.id === chatTab)
          const next = tabs[(at + step + tabs.length) % tabs.length]
          openChat(next.id)
          document.getElementById(`chat-tab-${next.id}`)?.focus()
        }}
      >
        {tabs.map((tab) => {
          const mark = dot(tab.id)
          const Icon = TAB_ICON[tab.id]
          const name = tab.id === 'peek' && readingDraft ? t.chatView.draftTab : tab.label
          return (
            <button
              key={tab.id}
              type="button"
              role="tab"
              id={`chat-tab-${tab.id}`}
              data-testid={`chat-tab-${tab.id}`}
              aria-selected={chatTab === tab.id}
              aria-controls={`chat-panel-${tab.id}`}
              aria-label={name}
              aria-describedby={mark !== null ? `chat-tab-dot-${tab.id}` : undefined}
              title={name}
              tabIndex={chatTab === tab.id ? 0 : -1}
              onClick={() => openChat(tab.id)}
              className={cn(
                'focus-ring tactile relative flex size-7 shrink-0 items-center justify-center rounded-sm',
                chatTab === tab.id
                  ? 'bg-background text-foreground shadow-raised'
                  : 'text-muted-foreground hover:text-foreground'
              )}
            >
              <Icon aria-hidden className="size-4" />
              {mark !== null && (
                <>
                  <span
                    aria-hidden
                    className={cn(
                      'absolute top-0.5 right-0.5 inline-block size-1.5 rounded-full bg-primary',
                      mark !== 'unseen' && 'animate-pulse'
                    )}
                  />
                  <span id={`chat-tab-dot-${tab.id}`} className="sr-only">
                    {t.chatView.dot[mark]}
                  </span>
                </>
              )}
            </button>
          )
        })}
      </div>
      <Button
        variant="ghost"
        size="icon"
        aria-label={t.chatView.newConversation}
        title={t.chatView.newConversation}
        data-testid="chat-new"
        disabled={chat === null}
        onClick={() => {
          chat?.newConversation()
          askChat()
        }}
        className="size-8 shrink-0 text-muted-foreground"
      >
        <Plus aria-hidden />
      </Button>
      {floating && (
        <Button
          variant="ghost"
          size="icon"
          aria-label={t.chatView.collapse}
          data-testid="collapse-chat"
          title={t.chatView.collapse}
          onClick={toggleChat}
          className="size-8 shrink-0"
        >
          <PanelRightClose aria-hidden />
        </Button>
      )}
    </div>
  )
}
