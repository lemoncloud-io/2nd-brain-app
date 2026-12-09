// 가짜 백엔드 — Rust 명령 대신 답한다. 답의 모양은 bindings 의 commands 반환 타입에 묶여 있어(Handlers) 바인딩이 바뀌면
// typecheck 가 여기서 깨진다(플랜 s24 Review Focus: 가짜 백엔드가 실제 바인딩 모양과 어긋남).
// 모르는 명령은 기록하고 거절한다 — spec 이 window.__fake.unknown 으로 본다.
// 상태는 메모리의 작은 세계(World) 하나다: 주소의 ?world= 로 첫 실행(fresh)·준비 끝(ready) 중에서 시작한다.
import { mockIPC, mockWindows } from '@tauri-apps/api/mocks'
import { emit } from '@tauri-apps/api/event'
import type {
  ChatEvent_Serialize,
  ChatMessage_Serialize,
  commands,
  EngineEvent_Serialize,
  EngineStatus_Serialize,
  ReviewPage,
  TreeEntry,
  VaultStatus_Serialize,
  WikiListEntry_Serialize
} from '../../src/shared/ipc/bindings'
import { searchPages } from '../../src/shared/wiki/search'
import { DEMO_VAULT_DIR, demoAnswer, demoDraft, demoFiles, type DemoLang } from './demo-vault'

type Commands = typeof commands
type Reply<K extends keyof Commands> = Awaited<ReturnType<Commands[K]>>
/** 명령 이름(camelCase) → 답. 인자는 bindings 가 보내는 그대로(객체) */
export type Handlers = {
  [K in keyof Commands]?: (args: Record<string, unknown>) => Reply<K> | Promise<Reply<K>>
}

/** spec 이 고르는 첫 상태 — fresh: AI 프로그램이 없는 첫 실행, ready: 연결·보관함이 끝나 위키화를 기다리는 자료 하나 */
export type WorldName = 'fresh' | 'ready'

interface Chat {
  id: string
  title: string
  updatedAt: number
  messages: ChatMessage_Serialize[]
}

interface World {
  engine: 'missing' | 'logged-out' | 'ok'
  /** 설정에서 고른 엔진·모델 — ?engineKind=pi 로 고른 채 연다 */
  engineKind: 'claude' | 'codex' | 'pi' | 'opencode'
  model: string | null
  /** 채팅 모델 메뉴에서 고른 생각 깊이 */
  effort: string | null
  purpose: string | null
  vaultDir: string | null
  files: Map<string, string>
  /** 위키화가 만든 초안 — 승인 전 */
  draft: { branch: string; pages: ReviewPage[]; texts: Map<string, string> } | null
  chats: Chat[]
}

export interface FakeControl {
  world: WorldName
  calls: { cmd: string; args: unknown }[]
  unknown: string[]
  /** 핸들러가 찾은 인자가 없던 호출(명령 이름.인자 이름) — 바인딩의 인자 이름이 바뀌면 여기 남는다 */
  badArgs: string[]
  /** 렌더러가 diagnostics 로 보고한 오류 — spec 이 0 을 본다 */
  reported: string[]
  emit: (event: string, payload: unknown) => Promise<void>
  /** ?holdIngest — 위키화가 글 조각을 보낸 뒤 이것을 부를 때까지 멈춘다(도는 중 화면을 보는 spec) */
  releaseIngest: () => void
  /** 웹 탭이 연 주소 — 보관함 도구가 열렸는지 본다 */
  webOpened: string[]
  /** 도구 창으로 연 주소(launch_window) */
  toolWindows: string[]
  /** 렌더러가 보낸 확인 답 — 한 요청에 한 번만 와야 한다 */
  launchAnswers: { requestId: number; allow: boolean }[]
  /** 채팅 AI 의 launch 도구가 Doki 에 요청한 것처럼(소켓 길) 확인을 띄운다 */
  agentLaunch: (id: string) => Promise<void>
}

declare global {
  interface Window {
    __fake: FakeControl
  }
}

export const VAULT_DIR = '/Users/e2e/Documents/Doki'
export const TEAM_VAULT_DIR = '/Users/e2e/Documents/Team'
const EMAIL = 'e2e@example.com'
const START_DONE_KEY = 'second-brain.start.done'
const TOUR_SEEN_KEY = 'second-brain.tour.seen'
/** 위키화를 기다리는 자료가 놓이는 곳(renderer lib/clippings.ts INBOX) */
const INBOX = 'Clippings/'

const SEED: [string, string][] = [
  ['AGENTS.md', '# 보관함 안내\n'],
  ['wiki/INDEX.md', '# INDEX\n\n- [[keep-page]]\n'],
  ['wiki/keep-page.md', '# Keep page\n\n웹 e2e 가 여는 위키 페이지.\n'],
  ['Clippings/note.md', '# e2e clipping\n\nbody\n']
]

const freshWorld = (): World => ({
  engine: 'missing',
  engineKind: 'claude',
  model: null,
  effort: null,
  purpose: null,
  vaultDir: null,
  files: new Map(),
  draft: null,
  chats: []
})

const readyWorld = (): World => ({
  engine: 'ok',
  engineKind: 'claude',
  model: null,
  effort: null,
  purpose: null,
  vaultDir: VAULT_DIR,
  files: new Map(SEED),
  draft: null,
  chats: []
})

/** 편집 충돌 검사용 값 — 진짜 sha256 일 필요는 없고 글마다 달라지면 된다 */
const hashOf = (text: string): string => {
  let h = 0
  for (let i = 0; i < text.length; i += 1) h = (h * 31 + text.charCodeAt(i)) | 0
  return (h >>> 0).toString(16).padStart(8, '0')
}

const titleOf = (rel: string, text: string): string =>
  /^# (.+)$/m.exec(text)?.[1] ?? rel.split('/').at(-1)!.replace(/\.md$/, '')

const camel = (snake: string): string =>
  snake.replace(/_([a-z0-9])/g, (_, c: string) => c.toUpperCase())

const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms))

/** ?launch — 보관함이 볼트 뷰어를 선언했다(Rust launcher 가 viewers.yml 에서 읽는 것과 같은 모양) */
const LAUNCHERS = [
  {
    id: 'knowledge-viewer',
    title: '볼트 뷰어',
    description: '볼트 문서를 렌더해 읽는 뷰어',
    ask: '볼트 뷰어 열어줘',
    runnable: true,
    apps: [{ id: 'issue-desk', title: 'Issue Desk' }]
  },
  {
    id: 'hybrid-app',
    title: '하이브리드 앱 셸',
    description: '',
    ask: '〈앱〉 시작',
    runnable: false,
    apps: []
  }
]
const LAUNCH_URL = 'http://127.0.0.1:8778/'

export const installFakeBackend = (params: URLSearchParams): void => {
  const worldName: WorldName = params.get('world') === 'ready' ? 'ready' : 'fresh'
  const w = worldName === 'ready' ? readyWorld() : freshWorld()
  // ?demo=en|ko — README 스크린샷용 데모 보관함(demo-vault.ts)과 승인을 기다리는 초안 하나
  const demoParam = params.get('demo')
  const demo: DemoLang | null = demoParam === 'en' || demoParam === 'ko' ? demoParam : null
  if (demo !== null && w.vaultDir !== null) {
    w.vaultDir = DEMO_VAULT_DIR[demo]
    w.files = new Map(demoFiles(demo))
    const draft = demoDraft(demo)
    w.draft = { branch: 'app/ingest-2026-12-09', pages: draft.pages, texts: new Map(draft.texts) }
  }
  // ?engine=missing — 보관함은 있고 AI 프로그램만 없는 세계(도구 열기는 AI 없이 된다)
  if (params.get('engine') === 'missing') w.engine = 'missing'
  // GitHub 로그인 상태 — 아래 githubAuthState·githubSignOut 가 읽고 바꾼다
  let signedIn = worldName === 'ready' && params.get('github') !== 'out'
  const launchers = params.has('launch') ? LAUNCHERS : []
  const kind = params.get('engineKind')
  if (kind === 'codex' || kind === 'pi' || kind === 'opencode') w.engineKind = kind
  // ?engineAuth=out — 설치는 됐고 로그인(쓸 모델)이 없다
  if (params.get('engineAuth') === 'out') w.engine = 'logged-out'
  // 준비가 끝난 사람은 시작하기가 아니라 문서 자리로 연다 — 앱이 그 힌트를 localStorage 에서 읽는다(lib/start-done.ts)
  if (worldName === 'ready') localStorage.setItem(START_DONE_KEY, '1')
  // ?firstRun — 소개 투어를 본 기록 없이 연다(lib/tour-seen.ts). 기록이 없으면 첫 준비를 마칠 때 투어가 저절로 뜬다
  if (!params.has('firstRun')) localStorage.setItem(TOUR_SEEN_KEY, '1')

  const control: FakeControl = {
    world: worldName,
    calls: [],
    unknown: [],
    badArgs: [],
    reported: [],
    emit: (event, payload) => emit(event, payload),
    releaseIngest: () => undefined,
    webOpened: [],
    toolWindows: [],
    launchAnswers: [],
    agentLaunch: (id) => askLaunch(id, 'agent')
  }
  window.__fake = control

  // pi·opencode 는 계정 이메일을 모른다 — 제공자마다 로그인이 따로다
  const signsInByTerminal = (): boolean => w.engineKind === 'pi' || w.engineKind === 'opencode'
  const engineStatus = (): EngineStatus_Serialize => ({
    engine: w.engineKind,
    cli:
      w.engine === 'missing'
        ? { missing: true, kind: 'not-installed', label: w.engineKind, detail: '' }
        : { path: '/usr/local/bin/' + w.engineKind, version: '2.0.0' },
    auth: {
      loggedIn: w.engine === 'ok',
      email: w.engine === 'ok' && !signsInByTerminal() ? EMAIL : null,
      authMethod: null,
      unknown: false
    }
  })

  const vaultStatus = (starter: boolean): VaultStatus_Serialize => ({
    vaultDir: w.vaultDir,
    valid: w.vaultDir !== null,
    missing: [],
    kind: w.vaultDir === null ? null : 'full',
    // ?recent=more — 최근 보관함이 둘이다(홈 카드에서 다른 보관함으로 바꾸는 spec)
    recentVaults:
      w.vaultDir === null
        ? []
        : params.get('recent') === 'more'
          ? [w.vaultDir, TEAM_VAULT_DIR]
          : [w.vaultDir],
    error: null,
    adopted: null,
    starter: starter ? { via: 'local' } : null
  })

  const tree = (): TreeEntry[] => {
    const dirs = new Set<string>()
    const out: TreeEntry[] = []
    for (const [rel, text] of w.files) {
      const parts = rel.split('/')
      for (let i = 1; i < parts.length; i += 1) dirs.add(parts.slice(0, i).join('/'))
      out.push({
        rel,
        kind: 'file',
        // Rust 와 같은 꼴 — 점 포함 소문자(".md"), 확장자 없으면 빈 문자열
        ext: rel.includes('.') ? `.${rel.split('.').at(-1)!.toLowerCase()}` : '',
        mtimeMs: 0,
        size: text.length
      })
    }
    for (const rel of dirs) out.push({ rel, kind: 'dir', ext: '', mtimeMs: 0, size: 0 })
    return out.sort((a, b) => a.rel.localeCompare(b.rel))
  }

  const wikiPages = (): WikiListEntry_Serialize[] =>
    [...w.files]
      .filter(([rel]) => rel.startsWith('wiki/') && rel.endsWith('.md'))
      .map(([rel, text]) => ({
        rel,
        slug: rel.slice('wiki/'.length, -'.md'.length),
        title: titleOf(rel, text),
        frontmatter: null,
        links: [...text.matchAll(/\[\[([^\]|#]+)/g)].map((m) => ({ target: m[1]! })),
        mtimeMs: 0,
        size: text.length
      }))

  const waiting = (): string[] =>
    [...w.files.keys()].filter(
      (rel) => rel.startsWith(INBOX) && !rel.slice(INBOX.length).includes('/')
    )

  const wikiChanged = (rels: string[]): Promise<void> => emit('wiki:changed', rels)
  const ingestEvent = (e: EngineEvent_Serialize): Promise<void> => emit('ingest:event', e)
  const chatEvent = (conversationId: string, event: ChatEvent_Serialize): Promise<void> =>
    emit('chat:event', { conversationId, event })

  /** 승인 카드가 기다리는 답 — 요청 id → 화면이 고른 답을 받는 쪽 */
  const permissions = new Map<string, (answer: string) => void>()

  /** "고쳐" 가 든 질문은 쓰기 도구를 쓰려 한다 — 진짜 세션처럼 승인 카드를 띄우고 화면의 답을 기다린다 */
  const askPermission = async (chat: Chat): Promise<string> => {
    const id = crypto.randomUUID()
    const answered = new Promise<string>((resolve) => permissions.set(id, resolve))
    await chatEvent(chat.id, {
      type: 'permission',
      id,
      tool: 'Edit',
      target: 'wiki/keep-page.md'
    })
    return answered
  }

  /** 질문 하나에 답을 흘린다 — 진짜 세션처럼 명령은 먼저 돌아가고 답은 이벤트로 온다 */
  const answer = async (chat: Chat, question: string): Promise<void> => {
    if (demo !== null) {
      const { text, refs } = demoAnswer(demo)
      for (const rel of refs) await chatEvent(chat.id, { type: 'tool', name: 'Read', target: rel })
      await chatEvent(chat.id, { type: 'refs', rels: refs })
      await chatEvent(chat.id, { type: 'text', text })
      chat.messages.push(
        { role: 'user', text: question, refs: [] },
        { role: 'assistant', text, refs }
      )
      chat.updatedAt = Date.now()
      await chatEvent(chat.id, { type: 'done', ok: true, canceled: false })
      return
    }
    await sleep(50)
    if (question.includes('고쳐')) {
      const choice = await askPermission(chat)
      const text = choice === 'deny' ? '고치지 않았어요.' : 'keep-page 를 고쳤어요.'
      await chatEvent(chat.id, { type: 'text', text })
      chat.messages.push(
        { role: 'user', text: question, refs: [] },
        { role: 'assistant', text, refs: [] }
      )
      chat.updatedAt = Date.now()
      await chatEvent(chat.id, { type: 'done', ok: true, canceled: false })
      return
    }
    const text = 'keep-page 를 보면 웹 e2e 가 여는 위키 페이지예요.'
    // 진짜 세션처럼 답 전에 도구 하나를 쓴다 — 답 턴의 "N단계 실행" 줄이 선다
    await chatEvent(chat.id, { type: 'tool', name: 'Read', target: 'wiki/keep-page.md' })
    await chatEvent(chat.id, { type: 'refs', rels: ['wiki/keep-page.md'] })
    await chatEvent(chat.id, { type: 'text', text })
    chat.messages.push(
      { role: 'user', text: question, refs: [] },
      { role: 'assistant', text, refs: ['wiki/keep-page.md'] }
    )
    chat.updatedAt = Date.now()
    await chatEvent(chat.id, { type: 'done', ok: true, canceled: false })
  }

  // bindings 는 인자를 늘 이름 있는 객체로 보낸다(선택 인자는 null) — 핸들러가 찾는 이름이 없으면 바인딩과 어긋난 것이다
  let current = ''
  const arg = (a: Record<string, unknown>, key: string): unknown => {
    if (!(key in a)) {
      control.badArgs.push(current + '.' + key)
      throw new Error('fake backend: ' + current + ' has no argument ' + key)
    }
    return a[key]
  }

  // 도구 열기 — 확인을 기다리는 요청(요청 번호 → 도구)
  const launchAsks = new Map<number, (typeof LAUNCHERS)[number]>()
  // 요청이 실은 도구 안 자리(`/apps/<id>`) — ready 주소에 붙는다
  const launchPaths = new Map<number, string>()
  let launchNo = 0
  const launchEvent = (
    tool: (typeof LAUNCHERS)[number],
    requestId: number,
    phase: string,
    url: string | null = null,
    origin = 'button'
  ): Promise<void> =>
    emit('launch:event', {
      requestId,
      phase,
      origin,
      id: tool.id,
      title: tool.title,
      command: ['node', 'start.js'],
      cwd: 'projects/knowledge-viewer/config/app',
      url,
      problem: null,
      detail: null,
      alreadyRunning: false,
      elapsedMs: 0
    })
  const askLaunch = async (
    id: string,
    origin: 'button' | 'agent',
    path: string | null = null
  ): Promise<void> => {
    const tool = launchers.find((t) => t.id === id && t.runnable)
    if (tool === undefined) return
    launchNo += 1
    launchAsks.set(launchNo, tool)
    if (path !== null) launchPaths.set(launchNo, path)
    await launchEvent(tool, launchNo, 'confirm', null, origin)
  }

  const handlers: Handlers = {
    appGetInfo: () => ({
      version: '0.0.0-web-e2e',
      platform: 'darwin',
      runtimeVersion: 'web e2e'
    }),
    settingsGetLanguage: () => demo ?? 'ko',
    settingsSetLanguage: (a) => {
      const language = arg(a, 'language') === 'en' ? 'en' : 'ko'
      void emit('app:language-changed', language)
      return language
    },
    settingsSetTheme: (a) => (arg(a, 'theme') === 'dark' ? 'dark' : 'light'),
    settingsGetUiPrefs: () => ({ showFileExtensions: false, showChatMeters: false }),
    settingsSetUiPrefs: (a) => {
      const p = arg(a, 'prefs') as { showFileExtensions?: boolean; showChatMeters?: boolean }
      return {
        showFileExtensions: p.showFileExtensions ?? false,
        showChatMeters: p.showChatMeters ?? false
      }
    },
    settingsGetChatDefaults: () => ({ permissionMode: 'ask', userSettings: true }),
    settingsGetOnboardingPurpose: () => w.purpose,
    settingsSetOnboardingPurpose: (a) => {
      w.purpose = String(arg(a, 'text') ?? '') || null
      return w.purpose
    },
    openExternal: () => undefined,
    openInBrowser: () => undefined,
    revealInFinder: () => undefined,
    closeWindow: () => undefined,
    appSetEditorDirty: () => undefined,
    // 웹 탭 — 웹 e2e 에는 자식 webview 가 없다. 열면 아무것도 뜨지 않고, 담기·캡처는 못 한다고 답한다
    webEnsure: (a) => {
      // 연 주소를 적는다 — 보관함 도구가 웹 탭으로 열렸는지 launch.spec 이 본다
      control.webOpened.push(String(arg(a, 'url')))
      return null
    },
    webNavigate: () => true,
    webSetBounds: () => null,
    webClose: () => null,
    webBack: () => null,
    webForward: () => null,
    webReload: () => null,
    webStop: () => null,
    webClip: () => ({ status: 'refused' as const, reason: { kind: 'page-unreadable' as const } }),
    webCapture: () => null,
    // 웹 e2e 는 업데이트를 받지 않는 빌드다 — 화면이 업데이트 칸을 감춘다.
    // ?update=ready 만 새 버전을 받아 둔 상태로 연다(로고 점·"다시 시작" 항목을 보는 spec)
    updateGetState: () =>
      params.get('update') === 'ready'
        ? { kind: 'ready' as const, version: '9.9.9' }
        : { kind: 'off' as const },
    updateCheck: () => undefined,
    updateInstall: () => false,
    diagnosticsGetState: () => ({ developerMode: false, traceStartedAt: null }),
    diagnosticsReportError: (a) => {
      control.reported.push(JSON.stringify(arg(a, 'report')))
      return undefined
    },

    mcpGetServers: () => [],
    // 설정의 "다른 AI 에서 이 보관함 쓰기" 칸 — 셋 다 연결 없음
    mcpConnections: () =>
      (['claude-code', 'claude-desktop', 'codex'] as const).map((target) => ({
        target,
        link: { state: 'absent' as const }
      })),

    engineGetStatus: () => engineStatus(),
    engineGetSettings: () => ({
      engine: w.engineKind,
      model: w.model,
      draftModel: null,
      effort: w.effort
    }),
    // 엔진을 바꾸면 모델은 기본으로 — Rust set_engine_settings 처럼 넘어온 값만 남긴다
    engineSetSettings: (a) => {
      const s = arg(a, 'settings') as {
        engine: World['engineKind']
        model: string | null
        effort: string | null
      }
      w.engineKind = s.engine
      w.model = s.model ?? null
      w.effort = s.effort ?? null
      return { engine: w.engineKind, model: w.model, draftModel: null, effort: w.effort }
    },
    // CLI 목록 + 이 PC 의 ollama 모델(crates/doki-cli models)
    // fresh 는 "목록 다시 읽기" — spec 이 calls 로 본다
    engineListModels: (a) => {
      arg(a, 'fresh')
      if (w.engineKind === 'pi') return ['zai/glm-5.3', 'ollama/qwen3:4b']
      if (w.engineKind === 'opencode') return ['opencode/big-pickle', 'ollama/qwen3:4b']
      return []
    },
    engineInstall: async () => {
      await emit('engine:install-event', 'Downloading claude…')
      await sleep(100)
      w.engine = 'logged-out'
      return { ok: true, version: '2.0.0', reason: null, detail: '' }
    },
    // 브라우저 로그인은 앱 밖에서 끝난다 — 화면은 2초마다 다시 묻는다(engine-connect LOGIN_POLL)
    engineStartLogin: () => {
      setTimeout(() => {
        w.engine = 'ok'
      }, 200)
      return null
    },
    engineLogout: () => {
      w.engine = 'logged-out'
      return engineStatus()
    },

    vaultGetStatus: () => vaultStatus(false),
    // 최근 보관함으로 바꾸기 — 가짜는 파일을 바꾸지 않고 불렀다는 것만 남긴다(calls)
    vaultOpenRecent: () => vaultStatus(false),
    // 새 보관함 — 폴더 고르기는 가짜에 없다. 불렀다는 것만 남긴다
    vaultCreate: () => vaultStatus(false),
    vaultCreateStarter: async () => {
      await sleep(50)
      w.vaultDir = VAULT_DIR
      w.files = new Map(SEED.filter(([rel]) => !rel.startsWith(INBOX)))
      void wikiChanged([])
      return vaultStatus(true)
    },
    vaultListTree: () => tree(),
    // 시작 체크리스트·트리 배지·되돌리기·새 창 — 보관함 기록이 없는 가짜라 진행 없음·배지 없음·할 일 없음
    vaultGetJourney: () =>
      w.vaultDir === null
        ? null
        : {
            clippings: [...w.files.keys()].filter((rel) => rel.startsWith(INBOX)).length,
            ingested: false,
            merged: false
          },
    vaultGetChanges: () => ({}),
    vaultRestore: () =>
      w.vaultDir === null
        ? { status: 'refused', reason: { kind: 'no-vault' } }
        : { status: 'done', carried: [], awaiting: [] },
    vaultOpenInNewWindow: () => ({ status: 'cancelled' }),
    vaultListDocs: () =>
      [...w.files]
        .filter(([rel]) => rel.endsWith('.md'))
        .map(([rel, text]) => ({ rel, title: titleOf(rel, text) })),
    wikiListPages: () => wikiPages(),
    wikiListGraphPages: () =>
      wikiPages().map(({ rel, slug, frontmatter, links }) => ({ rel, slug, frontmatter, links })),
    wikiListTags: () => [],
    wikiCheckboxCounts: () => ({}),
    wikiReadPage: (a) => {
      const text = w.files.get(String(arg(a, 'rel'))) ?? ''
      return { text, hash: hashOf(text) }
    },
    wikiGetEditLock: () => null,
    wikiLint: () => ({ structure: [], verify: { status: 'pass' } }),
    lintAiPages: () => [...w.files.keys()].filter((rel) => rel.startsWith('wiki/')).length,
    wikiDocHistory: () => ({
      versions: [],
      recorded: true,
      truncated: false,
      labelsPartial: false
    }),
    wikiUnlinkedMentions: () => [],
    searchWiki: (a) => {
      const q = String(arg(a, 'query') ?? '').toLowerCase()
      if (demo !== null)
        return searchPages(
          wikiPages().map((p) => ({
            ...p,
            body: (w.files.get(p.rel) ?? '').replace(/^---\n[\s\S]*?\n---\n/, '')
          })),
          q,
          20
        )
      return wikiPages()
        .filter((p) => p.title.toLowerCase().includes(q) || p.slug.includes(q))
        .map((p) => ({ rel: p.rel, title: p.title, score: 1, snippet: p.title }))
    },

    ingestQueue: () =>
      waiting().map((rel) => ({
        clippingName: rel.slice(INBOX.length),
        rawName: rel.slice(INBOX.length),
        sha: hashOf(rel),
        status: 'pending',
        attempts: 0,
        updatedAt: 0
      })),
    ingestStart: async () => {
      const clips = waiting()
      if (clips.length === 0) return { status: 'failed', reason: { kind: 'nothing-queued' } }
      await emit('activity:changed', true)
      // 멈춤 문은 조각을 보내기 전에 단다 — spec 이 조각을 본 뒤 바로 풀어도 놓치지 않게
      const hold = params.has('holdIngest')
        ? new Promise<void>((release) => {
            control.releaseIngest = release
          })
        : Promise.resolve()
      const names = clips.map((rel) => rel.slice(INBOX.length))
      const progress = (
        state: 'waiting' | 'writing' | 'done',
        pages: string[]
      ): EngineEvent_Serialize => ({
        type: 'phase',
        phase: 'draft',
        progress: {
          done: state === 'done' ? names.length : 0,
          total: names.length,
          pages: pages.length * names.length,
          sources: names.map((name) => ({
            name,
            title: name.replace(/\.md$/, ''),
            state,
            pages
          }))
        }
      })
      await ingestEvent({ type: 'phase', phase: 'engine', progress: null })
      await ingestEvent(progress('waiting', []))
      await ingestEvent(progress('writing', []))
      await sleep(50)
      for (const text of ['@@ wiki/new-page.md\n', '# New page\n']) {
        await ingestEvent({ type: 'text-delta', text })
      }
      await hold
      await ingestEvent({ type: 'text', text: '@@ wiki/new-page.md\n# New page\n' })
      await ingestEvent(progress('done', ['New page', 'Drop page']))
      await ingestEvent({ type: 'phase', phase: 'assemble', progress: null })
      // 자료는 raw/ 로 옮겨 간다 — 위키화가 끝난 자료는 기다리는 목록에서 빠진다
      for (const rel of clips) {
        w.files.set('raw/' + rel.slice(INBOX.length), w.files.get(rel) ?? '')
        w.files.delete(rel)
      }
      const branch = 'app/ingest-2026-12-01'
      w.draft = {
        branch,
        pages: [
          { path: 'wiki/drop-page.md', slug: 'drop-page', status: 'added', edited: false },
          { path: 'wiki/new-page.md', slug: 'new-page', status: 'added', edited: false }
        ],
        texts: new Map([
          ['wiki/drop-page.md', '# Drop page\n'],
          ['wiki/new-page.md', '# New page\n']
        ])
      }
      await ingestEvent({ type: 'done', ok: true, canceled: false })
      void wikiChanged([...clips, ...clips.map((rel) => 'raw/' + rel.slice(INBOX.length))])
      await emit('activity:changed', false)
      return { status: 'succeeded', branch }
    },
    ingestCancel: () => undefined,

    reviewList: () =>
      w.draft === null
        ? { status: 'failed', reason: { kind: 'idle' } }
        : {
            status: 'ready',
            listing: {
              branch: w.draft.branch,
              defaultBranch: 'main',
              pages: w.draft.pages,
              others: []
            }
          },
    reviewFinalize: async (a) => {
      const draft = w.draft
      if (draft === null) return { status: 'failed', reason: { kind: 'idle' } }
      const rejected = arg(a, 'rejected') as string[]
      // Rust 는 목록에 없는 거절 경로를 unknown-reject 로 거절한다(doki-review finalize.rs)
      const unknown = rejected.filter((rel) => !draft.pages.some((p) => p.path === rel))
      if (unknown.length > 0)
        return { status: 'failed', reason: { kind: 'unknown-reject', paths: unknown } }
      for (const [rel, text] of draft.texts) if (!rejected.includes(rel)) w.files.set(rel, text)
      w.draft = null
      void wikiChanged([...draft.texts.keys()].filter((rel) => !rejected.includes(rel)))
      // Rust 는 거절한 페이지를 경로가 아니라 slug 로 돌려준다(doki-review finalize.rs)
      const slugs = draft.pages.filter((p) => rejected.includes(p.path)).map((p) => p.slug)
      // 가짜 보관함에는 팀 저장소가 없다 — GitHub 쪽 칸은 비어 있다
      return {
        status: 'merged',
        branch: draft.branch,
        rejected: slugs,
        teamReview: null,
        shareError: null,
        published: null,
        publishError: null
      }
    },
    reviewItemsList: () => [],
    reviewItemsListDismissed: () => [],

    chatList: () => w.chats.map((c) => ({ id: c.id, title: c.title, updatedAt: c.updatedAt })),
    chatLoad: (a) => {
      const chat = w.chats.find((c) => c.id === arg(a, 'conversationId'))
      return chat ? { messages: chat.messages, permission: null } : null
    },
    chatSkills: () => ({ status: 'ready', skills: [] }),
    chatAsk: (a) => {
      if (w.vaultDir === null) return { status: 'failed', reason: { kind: 'no-vault' } }
      const question = String(arg(a, 'question') ?? '')
      const given = arg(a, 'conversationId')
      const id = typeof given === 'string' ? given : crypto.randomUUID()
      let chat = w.chats.find((c) => c.id === id)
      if (!chat) {
        chat = { id, title: question.slice(0, 40), updatedAt: Date.now(), messages: [] }
        w.chats.unshift(chat)
      }
      void answer(chat, question)
      return { status: 'started', conversationId: id }
    },
    chatStop: () => undefined,
    chatAnswerPermission: (a) => {
      const requestId = String(arg(a, 'requestId'))
      permissions.get(requestId)?.(String(arg(a, 'answer')))
      permissions.delete(requestId)
      return null
    },

    // 주소로 자료 넣기 — 진짜 판은 페이지를 받아 글로 바꾼다. 여기서는 주소의 마지막 조각으로 입력함에 파일 하나
    clipUrl: (a) => {
      if (w.vaultDir === null) return { status: 'refused', reason: { kind: 'no-vault' } }
      const url = new URL(String(arg(a, 'url')))
      const rel = INBOX + (url.pathname.split('/').filter(Boolean).pop() ?? url.hostname) + '.md'
      w.files.set(rel, '# ' + url.href + '\n')
      void wikiChanged([rel])
      return { status: 'added', path: w.vaultDir + '/' + rel }
    },

    getRemote: () => null,
    // 준비가 끝난 세계는 GitHub 에 로그인한 사람이다(홈의 계정 메뉴·로그아웃) — ?github=out 이면 로그인 전.
    // 첫 실행 세계는 로그인 전이다(시작하기가 로그인을 이끈다). 로그아웃하면 이 창 동안 로그인 전이다
    githubAuthState: () =>
      signedIn ? { loggedIn: true, login: 'e2e-user' } : { loggedIn: false, login: null },
    githubSignOut: () => {
      signedIn = false
    },
    // 팀 저장소 — 로그인하지 않은 세계: GitHub 로 가는 명령은 로그인부터 하라고 답한다(Rust 도 요청 없이 그렇게 답한다)
    githubOrgs: () => ({ status: 'failed', failure: { why: { kind: 'login' } } }),
    githubTeamVaults: () => ({ status: 'failed', failure: { why: { kind: 'login' } } }),
    createTeamRepo: () => ({
      status: 'failed',
      failure: { kind: 'github', failure: { why: { kind: 'login' } } }
    }),
    inviteMember: () => ({ status: 'failed', failure: { kind: 'link-first' } }),
    vaultImport: () => ({ ...vaultStatus(false), error: { code: 'need-login' } }),
    vaultJoinTeam: () => ({ ...vaultStatus(false), error: { code: 'need-login' } }),
    getSyncState: () => ({
      received: 0,
      conflicts: [],
      at: null,
      error: null,
      running: false,
      ahead: 0,
      aheadFiles: [],
      newDocs: [],
      behind: 0,
      shared: null,
      skipped: null,
      held: null,
      via: null
    }),
    // 받기 — 로그아웃하면 앱이 받기를 다시 돌린다. 가짜는 팀 저장소가 없어 로그인 전 건너뜀으로 답한다
    syncVault: () => ({
      received: 0,
      conflicts: [],
      at: null,
      error: null,
      running: false,
      ahead: 0,
      aheadFiles: [],
      newDocs: [],
      behind: 0,
      shared: null,
      skipped: 'signed-out',
      held: null,
      via: null
    }),
    // 계정 사용량 — 채팅 맨 아래 고리 카드가 읽는다(claude 엔진일 때)
    usageGetAccount: () => ({
      fiveHour: 12,
      sevenDay: 34,
      fiveHourResetsAt: null,
      sevenDayResetsAt: null,
      scoped: []
    }),

    // 보관함 선언 도구 — 진짜 판(src-tauri launcher.rs)처럼 확인 → 실행 → ready 를 launch:event 로 민다
    launchList: () => launchers,
    launchWindow: (a) => {
      control.toolWindows.push(String(arg(a, 'url')))
      void arg(a, 'title')
      return null
    },
    launchOpen: (a) => {
      const path = arg(a, 'path')
      void askLaunch(String(arg(a, 'id')), 'button', typeof path === 'string' ? path : null)
      return null
    },
    launchAnswer: (a) => {
      const requestId = Number(arg(a, 'requestId'))
      control.launchAnswers.push({ requestId, allow: arg(a, 'allow') === true })
      const pending = launchAsks.get(requestId)
      if (pending === undefined) return false
      launchAsks.delete(requestId)
      void (async () => {
        if (arg(a, 'allow') !== true) return launchEvent(pending, requestId, 'declined')
        await launchEvent(pending, requestId, 'starting')
        await sleep(50)
        const path = launchPaths.get(requestId) ?? '/'
        await launchEvent(pending, requestId, 'ready', new URL(path, LAUNCH_URL).href)
      })()
      return true
    }
  }

  mockIPC(
    (cmd, args) => {
      const name = camel(cmd)
      control.calls.push({ cmd: name, args })
      const handler = (
        handlers as Record<string, ((a: Record<string, unknown>) => unknown) | undefined>
      )[name]
      if (!handler) {
        control.unknown.push(name)
        throw new Error(`fake backend: ${cmd} is not faked`)
      }
      current = name
      return handler((args ?? {}) as Record<string, unknown>)
    },
    { shouldMockEvents: true }
  )
  // 창·웹뷰 정보 — 어댑터가 창에 놓인 파일을 듣는다(getCurrentWebview)
  mockWindows('main')
}
