// 웹 탭 어댑터(플랜 s29) — 문서 자리에 띄우는 웹 페이지. 페이지는 Rust 가 앱 창에 붙이는 자식 webview 이고,
// 렌더러는 자리(사각형)·주소·명령만 보낸다. 잘못된 탭 id·주소·자리는 Rust 가 조용히 무시한다(옛 판과 같다).
// 담기 거절은 종류로 와서 clip 어댑터의 사전 문장으로 바뀐다(`pageTooBig`·`pageUnreadable`·`pageSaving`).
import type { AppApi, WebState } from '../../../../shared/ipc-contract'
import { commands } from '../../../../shared/ipc/bindings'
import { runClip } from './clip'
import { subscribe } from './core'

/** 화면이 기다리지 않는 명령 — 실패해도 앱을 흔들지 않고 콘솔에만 남긴다 */
const quiet = (call: Promise<unknown>): Promise<void> =>
  call.then(
    () => undefined,
    (e: unknown) => console.error('[tauri-api] web command failed', e)
  )

export const webApi = {
  webEnsure: (tabId, url) => quiet(commands.webEnsure(tabId, url)),
  webNavigate: async (tabId, url) => {
    try {
      return await commands.webNavigate(tabId, url)
    } catch (e) {
      console.error('[tauri-api] web navigate failed', e)
      return false
    }
  },
  webSetBounds: (tabId, rect) => quiet(commands.webSetBounds(tabId, rect)),
  webClose: (tabId) => quiet(commands.webClose(tabId)),
  webBack: (tabId) => quiet(commands.webBack(tabId)),
  webForward: (tabId) => quiet(commands.webForward(tabId)),
  webReload: (tabId) => quiet(commands.webReload(tabId)),
  webStop: (tabId) => quiet(commands.webStop(tabId)),
  webClip: (tabId) => runClip(() => commands.webClip(tabId)),
  webCapture: async (tabId) => {
    try {
      return await commands.webCapture(tabId)
    } catch {
      return null
    }
  },
  onWebState: (listener) => subscribe<WebState>('web:state', listener),
  onWebOpenRequest: (listener) => subscribe<string>('web:open-request', listener),
  // Tauri 자식 webview 는 페이지에 초점이 있을 때의 키를 가로챌 길이 없다(원격 페이지에 스크립트·IPC 를 넣지 않는다).
  // 그래서 이 이벤트는 오지 않는다 — 구독은 받아 두되 아무것도 쏘지 않는다
  onWebShortcut: () => () => undefined
} satisfies Pick<
  AppApi,
  | 'webEnsure'
  | 'webNavigate'
  | 'webSetBounds'
  | 'webClose'
  | 'webBack'
  | 'webForward'
  | 'webReload'
  | 'webStop'
  | 'webClip'
  | 'webCapture'
  | 'onWebState'
  | 'onWebOpenRequest'
  | 'onWebShortcut'
>
