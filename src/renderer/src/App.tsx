import { useCallback, useEffect, useRef, useState } from 'react'
import { PanelLeft } from 'lucide-react'
import { Sidebar } from './components/layout/sidebar'
import { ChatToggle } from './components/layout/chat-toggle'
import { HomeButton } from './components/layout/home-button'
import { VaultStatePill } from './components/layout/vault-state-pill'
import { PanelResizeHandle } from './components/layout/panel-resize-handle'
import { ViewIdProvider } from './components/layout/view-id-provider'
import { DocTabs } from './components/layout/doc-tabs'
import { WindowBar } from './components/layout/window-bar'
import {
  CHAT_DEFAULT_WIDTH,
  CHAT_MIN_WIDTH,
  RAIL_WIDTH,
  SIDEBAR_DEFAULT_WIDTH,
  SIDEBAR_MIN_WIDTH,
  chatFloats,
  chatMaxFor,
  fitsSidebar,
  floatingChatWidth,
  mainMinFor,
  sidebarMaxFor
} from './components/layout/shell-fit'
import { usePanelWidth } from './components/layout/use-panel-width'
import { Button } from './components/ui/button'
import { cn } from './lib/utils'
import { SetupGate, SetupProvider, type SetupNeed } from './components/setup-gate'
import { StartLanding } from './components/start-landing'
import { ResetOnFail } from './components/reset-on-fail'
import { IngestSection } from './pages/IngestSection'
import { useWorkbench, type ViewId } from './store/workbench'
import { lazyPart } from './components/lazy-part'
import { Nothing } from './components/part-states'
import { ChatPanel } from './views/chat/chat-panel'
import { CHAT_TABS } from './views/chat/chat-tabs'
import { ChatPaneHeader } from './views/chat/chat-pane-header'
import { SidecarAnnounce } from './components/layout/sidecar-announce'
import { useChatNarrowInit } from './views/chat/use-chat-narrow-init'
import { ChatProvider } from './views/chat/chat-provider'
import { Palette } from './components/palette'
import { NavigationGuard } from './components/navigation-guard'
import { useLaunchActive, useLaunchEvents } from './views/launch/use-launchers'
import { useWorkbenchShortcuts } from './hooks/use-workbench-shortcuts'
import { useCloseTabKey } from './hooks/use-close-tab-key'
import { useCloseGuard } from './hooks/use-close-guard'
import { useWebEvents } from './hooks/use-web-events'
import { useT } from './lib/i18n'

// 첫 화면에 안 쓰는 화면은 처음 볼 때 받는다
const StartView = lazyPart(() => import('./views/start-view').then((m) => m.StartView))
const DocView = lazyPart(() => import('./views/doc-view').then((m) => m.DocView))
const WebView = lazyPart(() => import('./views/web-view').then((m) => m.WebView))
const KnowledgeView = lazyPart(() => import('./views/knowledge-view').then((m) => m.KnowledgeView))
const ToolsView = lazyPart(() => import('./views/tools-view').then((m) => m.ToolsView))
const HomeView = lazyPart(() => import('./views/home-view').then((m) => m.HomeView))
const GuideView = lazyPart(() => import('./views/guide-view').then((m) => m.GuideView))
const PeekPane = lazyPart(() => import('./views/wiki/peek-pane').then((m) => m.PeekPane))
// 보관함 도구 실행 확인·진행 카드 — 띄울 것이 생길 때 받는다(받는 동안·못 받으면 아무것도 그리지 않고 다음 이벤트를 기다린다)
const LaunchHost = lazyPart(
  () => import('./views/launch/launch-host').then((m) => m.LaunchHost),
  Nothing,
  Nothing
)
// 소개 투어 — 처음 열 때 받는다(첫 화면 묶음 밖)
// 못 받으면 열림 표시를 내려 둔다 — 다음 누름이 다시 받는다
const closeTour = (): void => useWorkbench.getState().setTourOpen(false)
const Tour = lazyPart(
  () => import('./components/tour').then((m) => m.Tour),
  Nothing,
  () => <ResetOnFail reset={closeTour} />
)
// 설정 대화상자 — 처음 열 때 받는다(첫 화면 묶음 밖). 못 받으면 열림 표시를 내려 둔다 — 다음 누름이 다시 받는다
const SettingsDialog = lazyPart(
  () => import('./components/settings-dialog').then((m) => m.SettingsDialog),
  Nothing,
  // 열림 표시를 내리고 호스트를 걷는다 — 호스트를 걷어야 다음 누름이 실패한 조각 대신 새로 받는다
  ({ onFailed }) => <ResetOnFail reset={onFailed} />
)
const HistoryPane = lazyPart(() => import('./views/wiki/history-pane').then((m) => m.HistoryPane))

// 중앙은 처음 볼 때 마운트하고 그 뒤로는 숨기기만 한다 — 오가도 입력·선택·스크롤이 남는다.
// 안 본 화면까지 미리 마운트하면 숨은 그래프가 3D 를 받아 돌린다(2026-12-04 실측: 시작할 때 1.4MB)
// needs 가 끝나기 전에는 SetupGate 가 내용 대신 설정으로 가는 버튼을 보여 준다.
const VIEWS: { id: ViewId; needs: SetupNeed[]; Content: React.ComponentType }[] = [
  { id: 'start', needs: [], Content: StartView },
  { id: 'doc', needs: ['vault'], Content: DocView },
  // 웹 탭은 보관함 없이도 연다 — 담기만 보관함을 쓴다
  { id: 'web', needs: [], Content: WebView },
  { id: 'knowledge', needs: ['vault'], Content: KnowledgeView },
  // 도구 — 사이드바 단추는 보관함이 도구를 선언했을 때만 뜬다
  { id: 'tools', needs: ['vault'], Content: ToolsView },
  // 사용 안내는 준비 전에도 연다 — 준비가 안 끝났으면 안내가 시작하기로 보낸다
  { id: 'guide', needs: [], Content: GuideView },
  // 홈은 보관함 없이도 연다 — 최근 보관함에서 바꾸고 새로 만드는 곳이다
  { id: 'home', needs: [], Content: HomeView }
]

// 옆 칸의 세입자 목록은 머리글이 들고 있다 — 칸·탭·진행 점이 한 곳에 있다.
const SIDEBAR_SHOWN_KEY = 'second-brain.sidebar.shown'

/** 접어 둔 사이드바는 다음 실행에도 접혀 있다 — 껐다 켤 때마다 다시 접는 일은 없다 */
const storedSidebarShown = (): boolean => {
  try {
    return localStorage.getItem(SIDEBAR_SHOWN_KEY) !== 'no'
  } catch {
    return true
  }
}

const rememberSidebarShown = (shown: boolean): void => {
  try {
    localStorage.setItem(SIDEBAR_SHOWN_KEY, shown ? 'yes' : 'no')
  } catch {
    // 저장이 막혀도 이번 실행에서는 바뀐다
  }
}

/** 한 번이라도 고른 값들 — 고른 적 없는 화면은 아직 마운트하지 않는다 */
const useSeen = <T,>(current: T): ReadonlySet<T> => {
  const [seen, setSeen] = useState<ReadonlySet<T>>(() => new Set([current]))
  if (seen.has(current)) return seen
  const next = new Set([...seen, current])
  setSeen(next)
  return next
}

function App(): React.JSX.Element {
  const t = useT()
  const view = useWorkbench((s) => s.view)
  const chatOpen = useWorkbench((s) => s.chatOpen)
  const chatTab = useWorkbench((s) => s.chatTab)
  const tourOpen = useWorkbench((s) => s.tourOpen)
  const settingsOpen = useWorkbench((s) => s.settingsOpen)
  // 한 번 열면 닫아도 호스트를 둔다 — 절 몸통의 쓰던 입력이 남는다(components/settings-dialog.tsx)
  const [settingsMounted, setSettingsMounted] = useState(false)
  if (settingsOpen && !settingsMounted) setSettingsMounted(true)
  const dropSettings = useCallback(() => {
    useWorkbench.getState().closeSettings()
    setSettingsMounted(false)
  }, [])
  const seenViews = useSeen(view)
  const seenTabs = useSeen(chatTab)
  const toggleChat = useWorkbench((s) => s.toggleChat)
  const preview = useWorkbench((s) => s.preview)
  const previewing = preview !== null
  const leavePreview = useWorkbench((s) => s.leavePreview)
  const openKnowledge = useWorkbench((s) => s.openKnowledge)
  const refreshPages = useWorkbench((s) => s.refreshPages)
  const refreshDocs = useWorkbench((s) => s.refreshDocs)
  const refreshTree = useWorkbench((s) => s.refreshTree)
  const refreshChanges = useWorkbench((s) => s.refreshChanges)
  const [ingestRunning, setIngestRunning] = useState(false)
  useWorkbenchShortcuts()
  useCloseTabKey()
  useWebEvents()
  // 보관함 도구 열기 단계 — 확인 대화상자는 띄울 것이 있을 때만 받는다
  useLaunchEvents()
  const launchActive = useLaunchActive()

  // 창이 좁으면 사이드바가 접힌다 — 채팅이 320 까지 먼저 줄고, 그래도 모자랄 때다.
  // 그때는 토글도 잠근다: 펴 봐야 문서가 제 최소 아래로 눌린다. 채팅 칸을 접으면 자리가 나고 풀린다
  // 화면 확대로 문서·채팅 최소가 나란히 안 들어가면 채팅 칸은 문서 위에 뜬다 — 그때 채팅은 자리를 안 차지한다
  const [windowWidth, setWindowWidth] = useState(() => window.innerWidth)
  const [sidebarShown, setSidebarShown] = useState(storedSidebarShown)
  useEffect(() => {
    const onResize = (): void => setWindowWidth(window.innerWidth)
    window.addEventListener('resize', onResize)
    return () => window.removeEventListener('resize', onResize)
  }, [])
  const floating = chatFloats(windowWidth)
  // 좁은 창으로 열거나 좁아지면(화면 확대 포함) 채팅 칸은 접힌다 — 떠 있는 채팅이 문서를 덮고 토글도 덮는다
  useChatNarrowInit(floating)
  const roomy = fitsSidebar(windowWidth, chatOpen && !floating)
  // 미리보기 중에는 사이드바를 접지 않고 가리기만 한다 — sidebarShown(저장되는 값)은 그대로라 나오면 있던 그대로다
  const sidebarOpen = sidebarShown && roomy && !previewing
  // 저장은 효과에서 한 번 — 업데이터 안에서 쓰면 StrictMode 개발 빌드가 두 번 쓴다
  useEffect(() => rememberSidebarShown(sidebarShown), [sidebarShown])

  // 문서 머리 메뉴가 트리에 이름 칸을 시키면 접힌 사이드바를 먼저 편다 — 이름 칸이 보여야 한다(휴지통은 확인 창이 따로 떠서 펴지 않는다).
  // 자리가 모자란 창은 메뉴가 요청 전에 채팅 칸을 접거나(문서 + 사이드바 우선) 그 항목을 막는다 — 못 연 사이드바의 펼침 값은 저장하지 않는다.
  // 미리보기 중이면 store 가 먼저 나온다(requestTree). 구독은 요청이 올 때만 불린다
  useEffect(
    () =>
      useWorkbench.subscribe((state, before) => {
        const request = state.treeRequest
        if (request !== null && request !== before.treeRequest && request.kind !== 'trash')
          setSidebarShown(true)
      }),
    []
  )

  // 떠 있는 채팅 칸은 덮개다 — Esc나 바깥 누르기로 닫힌다. Esc는 칸 안에서만 받는다:
  // 편집기·엿보기의 Esc를 빼앗지 않게. 바깥 누르기는 칸 밖 pointerdown에 받는다(토글 단추 제외).
  const chatPaneRef = useRef<HTMLElement>(null)
  useEffect(() => {
    if (!floating || !chatOpen) return
    const onKey = (event: KeyboardEvent): void => {
      if (event.key === 'Escape' && chatPaneRef.current?.contains(document.activeElement)) {
        event.stopPropagation()
        toggleChat()
      }
    }
    const onOutside = (event: PointerEvent): void => {
      // 오른쪽 단추 메뉴는 덮개를 닫지 않는다 — 왼단추 누르기에만 닫힌다
      if (event.button !== 0) return
      const target = event.target
      // 채팅 토글 단추는 칸 밖에 있다 — 바깥 닫기와 단추 클릭이 겹치면 토글이 두 번 돌아 netto 0이 된다
      if (target instanceof Element && target.closest('[data-testid="toggle-chat"]')) return
      if (chatPaneRef.current && !chatPaneRef.current.contains(target as Node)) {
        toggleChat()
      }
    }
    document.addEventListener('keydown', onKey)
    document.addEventListener('pointerdown', onOutside)
    return () => {
      document.removeEventListener('keydown', onKey)
      document.removeEventListener('pointerdown', onOutside)
    }
  }, [floating, chatOpen, toggleChat])

  // 사이드바 상한은 채팅 칸의 최소 폭을 미리 비켜 준다 — 둘이 각자 자기 상한만 지키면
  // 합이 창을 넘어 문서가 min-width 아래로 눌린다
  const sidebarMax = useCallback(() => sidebarMaxFor(window.innerWidth, chatOpen), [chatOpen])
  const sidebarPanel = usePanelWidth({
    storageKey: 'second-brain.sidebar.width',
    minWidth: SIDEBAR_MIN_WIDTH,
    maxWidth: sidebarMax,
    defaultWidth: SIDEBAR_DEFAULT_WIDTH,
    edge: 'right',
    recheckKey: chatOpen
  })
  // 채팅 칸은 사이드바가 실제로 쓰는 폭을 빼고 남은 자리까지 — 사이드바 상한이 채팅 최소를
  // 지켜 주므로 이 값은 320 아래로 내려가지 않는다
  // 패널을 접어도 레일은 자리를 차지한다
  const chatWidth = sidebarOpen ? sidebarPanel.width : RAIL_WIDTH
  const chatMax = useCallback(() => chatMaxFor(window.innerWidth, chatWidth), [chatWidth])
  const chatPanel = usePanelWidth({
    storageKey: 'second-brain.chat.width',
    minWidth: CHAT_MIN_WIDTH,
    maxWidth: chatMax,
    defaultWidth: CHAT_DEFAULT_WIDTH,
    edge: 'left',
    recheckKey: chatWidth
  })

  useEffect(() => {
    // 진행 점 — main 의 vaultActivity 변화 푸시를 읽는다
    return window.api.onActivityChanged(setIngestRunning)
  }, [])

  // 고급 표시 — 설정 화면에서 바꾸면 store 가 바로 갱신한다. 여기서는 시작할 때 한 번 읽는다
  useEffect(() => {
    void useWorkbench.getState().loadUiPrefs()
  }, [])

  // 창 닫기·종료도 편집기를 떠나는 동작이다 — main 이 막고 확인을 세운다
  useCloseGuard()

  // 위키 페이지·보관함 문서·파일 트리 — 트리·Cmd+K·근거 인스펙터·기록이 같이 쓴다.
  // 디스크 변경·볼트 전환(빈 rels)마다 다시 읽는다.
  // 자동저장·볼트전환 때는 푸시가 몰린다 — 끝자락 한 번만 읽는다(겹친 왕복이 옛 답으로 덮지 않게)
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined
    const fire = (): void => {
      void refreshPages()
      void refreshDocs()
      void refreshTree()
      // 배지는 트리와 같은 신호를 탄다 — 새 푸시 채널도, 감시자 수정도 없다
      void refreshChanges()
    }
    const refresh = (): void => {
      if (timer !== undefined) clearTimeout(timer)
      timer = setTimeout(fire, 150)
    }
    fire()
    const off = window.api.onWikiChanged(refresh)
    return () => {
      if (timer !== undefined) clearTimeout(timer)
      off()
    }
  }, [refreshPages, refreshDocs, refreshTree, refreshChanges])

  return (
    <SetupProvider>
      <ChatProvider>
        <>
          <StartLanding />
          {tourOpen && <Tour />}
          {settingsMounted && <SettingsDialog open={settingsOpen} onFailed={dropSettings} />}
          <div className="flex h-full flex-col">
            {/* 창 맨 위 한 줄 — 사이드바·문서·채팅 칸 위를 가로지른다. macOS 는 이 줄이 제목 줄이다 */}
            <WindowBar
              leading={
                <>
                  <Button
                    variant="ghost"
                    size="icon"
                    aria-label={sidebarOpen ? t.shell.sidebarCollapse : t.shell.sidebarExpand}
                    aria-pressed={sidebarOpen}
                    data-testid="toggle-sidebar"
                    title={roomy ? undefined : t.shell.sidebarNarrow}
                    aria-disabled={!roomy}
                    onClick={() => {
                      // 미리보기 중 사이드바는 닫힌 것으로 보인다 — 누르면 열려는 것이니 미리보기를 나오며 펴 준다
                      // 채팅 칸이 돌아와 사이드바가 못 들어가면 채팅 칸은 접은 채 나온다(문서 + 사이드바 우선). 미리보기 중 roomy 는 "채팅을 접어도 들어가는가"다
                      if (preview !== null) {
                        leavePreview(
                          fitsSidebar(windowWidth, preview.chat && !floating) ? undefined : false
                        )
                        setSidebarShown(true)
                      } else if (roomy) setSidebarShown((was) => !was)
                    }}
                    // 35 줄 안에 초점 링까지 들어가게 32
                    className={roomy ? 'size-8' : 'size-8 opacity-50'}
                  >
                    <PanelLeft aria-hidden />
                  </Button>
                  <HomeButton />
                </>
              }
              trailing={
                // 맨 오른쪽 끝은 보관함 상태 알약 + 채팅 토글.
                // 접힌 채팅 칸이면 입력 아래 AI 연결 줄이 안 보인다 — 끊겼을 때만 토글의 점으로 알린다
                <>
                  <VaultStatePill />
                  <ChatToggle open={chatOpen} onToggle={toggleChat} />
                </>
              }
            >
              <DocTabs />
            </WindowBar>
            <div className="relative flex min-h-0 flex-1">
              {/* 접어도 언마운트하지 않는다 — 편 폴더·스크롤과 센 수가 살아 있어야 한다 */}
              <Sidebar
                panel={sidebarPanel}
                shown={sidebarOpen}
                hidden={previewing}
                onShowPanel={roomy ? () => setSidebarShown(true) : undefined}
              />

              {/* 문서 자리는 이 폭 아래로 줄지 않는다(창이 그보다 좁을 때만 창 폭) — 창이 좁으면 채팅 칸이 먼저, 그다음 사이드바가 준다.
              최소 폭은 shell-fit 의 상수 하나다 — 클래스로 또 적으면 두 곳이 갈라진다 */}
              <main
                style={{ minWidth: mainMinFor(windowWidth) }}
                className="relative flex flex-1 flex-col bg-background"
              >
                {VIEWS.map(({ id, needs, Content }) => (
                  <div
                    key={id}
                    // @container: 뷰 안에서 창이 아니라 중앙 칸의 폭으로 재단한다(목차 자리 등)
                    className={cn(
                      '@container min-h-0 flex-1 flex-col',
                      id === view ? 'flex' : 'hidden'
                    )}
                  >
                    <ViewIdProvider id={id}>
                      <SetupGate id={id} needs={needs}>
                        {seenViews.has(id) && <Content />}
                      </SetupGate>
                    </ViewIdProvider>
                  </div>
                ))}
              </main>

              {/* 채팅 칸 — 닫아도 언마운트하지 않는다. 진행 중인 위키화의 구독과 대화가 살아 있어야 한다.
              폭 상한은 usePanelWidth 한 곳에만 있다 — 클래스로 또 적으면 두 곳이 갈라진다 */}
              <aside
                ref={chatPaneRef}
                aria-label={t.shell.chatPane}
                data-testid="chat-pane"
                className={cn(
                  'flex-col border-l border-hairline bg-sidebar',
                  floating ? 'absolute inset-y-0 right-0 z-30 shadow-overlay' : 'relative',
                  chatOpen ? 'flex' : 'hidden'
                )}
                style={
                  floating
                    ? { width: floatingChatWidth(chatPanel.width, windowWidth) }
                    : { width: chatPanel.width, minWidth: CHAT_MIN_WIDTH }
                }
              >
                <ChatPaneHeader floating={floating} ingestRunning={ingestRunning} />
                <SidecarAnnounce />
                {CHAT_TABS.map((tab) => (
                  <div
                    key={tab.id}
                    id={`chat-panel-${tab.id}`}
                    role="tabpanel"
                    tabIndex={chatTab === tab.id ? 0 : -1}
                    aria-labelledby={`chat-tab-${tab.id}`}
                    className={cn(
                      'min-h-0 flex-1 flex-col outline-none',
                      chatTab === tab.id ? 'flex' : 'hidden'
                    )}
                  >
                    {tab.id === 'chat' && <ChatPanel />}
                    {tab.id === 'peek' && seenTabs.has('peek') && <PeekPane />}
                    {tab.id === 'ingest' && (
                      <IngestSection
                        onOpenReview={() => openKnowledge('review')}
                        onRunningChange={setIngestRunning}
                      />
                    )}
                    {tab.id === 'history' && seenTabs.has('history') && <HistoryPane />}
                  </div>
                ))}
                <PanelResizeHandle label={t.shell.chatPaneWidth} panel={chatPanel} />
              </aside>
            </div>
          </div>
          <Palette />
          <NavigationGuard />
          {launchActive && <LaunchHost />}
        </>
      </ChatProvider>
    </SetupProvider>
  )
}

export default App
