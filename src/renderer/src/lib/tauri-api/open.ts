// 바깥 열기·창 어댑터(플랜 s35) — openExternal·openInBrowser·revealInFinder·openInObsidian·closeWindow, 창에 놓인 파일 경로 보내기(watchDrops).
// 무엇을 열어도 되는지(http·https·mailto, 보관함 안 경로)는 Rust 가 가른다 — 거절은 조용하다(옛 판과 같다).
// Obsidian 은 거절 이유를 종류로 받아 사전 문장(옛 main 이 내던 문장과 같은 키)으로 바꾼다
import { getCurrentWebview } from '@tauri-apps/api/webview'
import type { AppApi } from '../../../../shared/ipc-contract'
import { commands, type ObsidianFailure } from '../../../../shared/ipc/bindings'
import { getT } from '../i18n'
import { routeDrop } from '../drop-paths'

const isFailure = (e: unknown): e is ObsidianFailure =>
  typeof e === 'object' && e !== null && 'kind' in e

const obsidianFailureText = (e: unknown): string => {
  const t = getT()
  if (isFailure(e)) return e.kind === 'no-vault' ? t.common.noVault : t.vaultMain.outsideVault
  return String(e)
}

let stopWatching: (() => void) | null = null

/**
 * 놓인 자리 → CSS px. Tauri 는 둘 다 PhysicalPosition 으로 싸지만 wry 가 담는 값이 OS 마다 다르다 —
 * macOS 는 draggingLocation 의 점(wry wkwebview/drag_drop.rs), Windows 는 ScreenToClient 의 물리 px
 * (wry webview2/drag_drop.rs)라 Windows 만 화면 배율로 나눈다. 값은 webview 기준인데 macOS 앱 webview 는
 * 제목 표시줄까지 덮고 페이지는 그 아래에서 시작한다(실측: webview 820 점·페이지 788) — 그 차이만큼 위로 올린다
 */
const dropPoint = async (position: { x: number; y: number }): Promise<{ x: number; y: number }> => {
  const ratio = window.devicePixelRatio
  const scale = /Mac/i.test(navigator.userAgent) ? 1 : ratio
  const size = await getCurrentWebview()
    .size()
    .catch(() => null)
  const top = size ? Math.max(0, size.height / ratio - window.innerHeight) : 0
  return { x: position.x / scale, y: position.y / scale - top }
}

/**
 * 창에 놓인 파일을 놓인 자리의 칸으로 보내기 시작한다 — 앱이 켜질 때 한 번(두 번 불러도 듣기는 하나).
 * 위치는 CSS px 로 바꿔 칸을 찾는다(dropPoint). 돌려준 함수가 듣기를 멈춘다
 */
export const watchDrops = (): (() => void) => {
  if (stopWatching) return () => undefined
  const failed = (err: unknown): void => console.error('[tauri-api] drag-drop watch failed', err)
  let unlisten: Promise<() => void>
  // 웹뷰 정보가 없는 환경(시험)에서는 getCurrentWebview 가 바로 던진다 — 듣지 못했으면 다음 부름이 다시 듣는다
  try {
    unlisten = getCurrentWebview().onDragDropEvent((event) => {
      if (event.payload.type !== 'drop') return
      const { paths, position } = event.payload
      void dropPoint(position).then((point) => routeDrop(paths, point))
    })
  } catch (err) {
    failed(err)
    return () => undefined
  }
  const stop = (): void => {
    if (stopWatching !== stop) return
    stopWatching = null
    unlisten.then((u) => u()).catch(() => undefined)
  }
  unlisten.catch((err: unknown) => {
    failed(err)
    if (stopWatching === stop) stopWatching = null
  })
  stopWatching = stop
  return stop
}

export const openApi = {
  openExternal: (url) => commands.openExternal(url),
  openInBrowser: (rel) => commands.openInBrowser(rel),
  revealInFinder: (rel) => commands.revealInFinder(rel),
  openInObsidian: async (rel) => {
    try {
      const opened = await commands.openInObsidian(rel ?? null)
      return { ok: true as const, via: opened.via }
    } catch (e) {
      return { error: obsidianFailureText(e) }
    }
  },
  closeWindow: () => commands.closeWindow()
} satisfies Pick<
  AppApi,
  'openExternal' | 'openInBrowser' | 'revealInFinder' | 'openInObsidian' | 'closeWindow'
>
