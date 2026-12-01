// 바깥 열기·창 어댑터(플랜 s35) — openExternal·openInBrowser·revealInFinder·openInObsidian·closeWindow·filePathForFile.
// 무엇을 열어도 되는지(http·https·mailto, 보관함 안 경로)는 Rust 가 가른다 — 거절은 조용하다(옛 판과 같다).
// Obsidian 은 거절 이유를 종류로 받아 사전 문장(옛 main 이 내던 문장과 같은 키)으로 바꾼다
import { getCurrentWebview } from '@tauri-apps/api/webview'
import type { AppApi } from '../../../../shared/ipc-contract'
import { commands, type ObsidianFailure } from '../../../../shared/ipc/bindings'
import { getT } from '../i18n'

const isFailure = (e: unknown): e is ObsidianFailure =>
  typeof e === 'object' && e !== null && 'kind' in e

const obsidianFailureText = (e: unknown): string => {
  const t = getT()
  if (isFailure(e)) return e.kind === 'no-vault' ? t.common.noVault : t.vaultMain.outsideVault
  return String(e)
}

const RECENT_DROPS = 64
/** 놓은 지 이만큼 지난 경로는 쓰지 않는다 — 나중에 고르기 창으로 고른 같은 이름 파일이 옛 경로로 가지 않게 */
const DROP_FRESH_MS = 10_000
let dropped: Array<{ path: string; at: number }> = []

const baseName = (path: string): string => path.split(/[\\/]/).pop() ?? path

/** 끌어다 놓은 경로를 기억한다 — 웹뷰 파일 객체는 경로가 없어 이 목록에서 이름으로 찾는다 */
export const rememberDrop = (paths: string[]): void => {
  const at = Date.now()
  dropped = [...dropped, ...paths.map((path) => ({ path, at }))].slice(-RECENT_DROPS)
}

let watching = false

/** 창에 놓인 파일의 경로를 받기 시작한다 — 앱이 켜질 때 한 번 */
export const watchDrops = (): void => {
  if (watching) return
  watching = true
  const failed = (err: unknown): void => console.error('[tauri-api] drag-drop watch failed', err)
  // 웹뷰 정보가 없는 환경(시험)에서는 getCurrentWebview 가 바로 던진다
  try {
    getCurrentWebview()
      .onDragDropEvent((event) => {
        if (event.payload.type === 'drop') rememberDrop(event.payload.paths)
      })
      .catch(failed)
  } catch (err) {
    failed(err)
  }
}

/** 파일 → 경로. 방금 놓인 것 중 이름이 같은 가장 새 경로를 한 번만 쓴다(쓴 경로는 지운다).
 *  못 찾으면 빈 글 — 고르기 창으로 고른 파일은 경로가 없다 */
export const pathForFile = (file: File): string => {
  const fresh = Date.now() - DROP_FRESH_MS
  dropped = dropped.filter((d) => d.at >= fresh)
  const at = dropped.findLastIndex((d) => baseName(d.path) === file.name)
  if (at < 0) return ''
  const [hit] = dropped.splice(at, 1)
  return hit.path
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
  closeWindow: () => commands.closeWindow(),
  filePathForFile: pathForFile
} satisfies Pick<
  AppApi,
  | 'openExternal'
  | 'openInBrowser'
  | 'revealInFinder'
  | 'openInObsidian'
  | 'closeWindow'
  | 'filePathForFile'
>
