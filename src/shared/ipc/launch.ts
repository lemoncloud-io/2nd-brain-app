// 보관함이 선언한 도구 열기 — 채팅 입력칸 "열기" 단추와 채팅 AI(doki-mcp launch 도구) 두 입구.
// Doki 가 확인 → 실행 → 웹 탭까지 한다(src-tauri launcher.rs). 실패는 종류(problem)로 오고 문장은 어댑터가 사전에서 만든다.

/** 입력칸 매칭용 도구 한 줄 — Rust launcher::LaunchItem */
export interface LaunchItem {
  id: string
  title: string
  description: string
  /** 이 도구를 여는 말 */
  ask: string | null
  /** Doki 가 켤 수 있다 — 아니면 단추를 내지 않고 AI 에 넘긴다 */
  runnable: boolean
  /** 도구 안의 앱 — openLauncher(id, `/apps/<앱 id>`) 로 연다 */
  apps: ToolApp[]
}

/** 도구 안 앱 한 줄 — Rust doki_launch::ToolApp */
export interface ToolApp {
  id: string
  title: string
}

export type LaunchPhase = 'confirm' | 'starting' | 'ready' | 'declined' | 'failed'

/** 열기 단계 하나 — Rust launcher::LaunchEvent + 어댑터가 붙인 화면 문장 */
export interface LaunchEvent {
  requestId: number
  phase: LaunchPhase
  /** button: 입력칸 단추 · agent: 채팅 AI 의 도구 호출 */
  origin: 'button' | 'agent'
  id: string
  title: string
  /** 확인 화면에 보일 명령(선언 그대로)·보관함 기준 폴더 */
  command: string[]
  cwd: string | null
  url: string | null
  problem: string | null
  /** problem 의 화면 문장(어댑터) */
  problemText: string | null
  detail: string | null
  alreadyRunning: boolean
  elapsedMs: number
}

export interface AppApiLaunch {
  /** 열린 보관함이 선언한 도구 — 없으면 빈 목록 */
  listLaunchers(): Promise<LaunchItem[]>
  /** 입력칸 "열기" — 곧바로 돌아오고 단계는 onLaunchEvent 로 온다. 실패면 화면 문장을 담은 Error */
  openLauncher(id: string, path?: string): Promise<void>
  /** 준비된 도구를 창으로 연다 — 도구마다 창 하나(이미 있으면 앞으로). 실패면 화면 문장을 담은 Error */
  openToolWindow(url: string, title: string): Promise<void>
  /** 확인 대화상자의 답 — 기다리는 요청이 없으면 false */
  answerLaunch(requestId: number, allow: boolean): Promise<boolean>
  onLaunchEvent(listener: (event: LaunchEvent) => void): () => void
}
