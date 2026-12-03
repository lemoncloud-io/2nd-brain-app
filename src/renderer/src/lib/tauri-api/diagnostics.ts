// 문제 해결 어댑터(플랜 s21) — 기록·가림·묶음은 Rust doki-diagnostics 가 한다. OS 창 문구는 여기서 사전으로 넘긴다.
// 성능 기록·프로세스 사용량(getProcessMetrics·startTrace·stopTrace)은 Chromium 기능이라 Tauri 판에 없다(not-ported 그대로)
import type { AppApi } from '../../../../shared/ipc-contract'
import { commands, type CommandError } from '../../../../shared/ipc/bindings'
import { getT } from '../i18n'

const isCommandError = (e: unknown): e is CommandError =>
  typeof e === 'object' && e !== null && 'code' in e && typeof (e as CommandError).code === 'string'

/** Rust 명령 오류 → Error — 화면은 toUserError 가 앞말을 붙이고 원문을 접는다 */
const rethrow = (error: unknown): never => {
  throw new Error(isCommandError(error) ? error.detail || error.code : String(error))
}

const two = (n: number): string => String(n).padStart(2, '0')

/** 파일 이름용 지역 시각 20261024-131500 — 정렬되고 경로에 못 쓰는 글자가 없다 */
export const stamp = (now: Date): string =>
  String(now.getFullYear()) +
  two(now.getMonth() + 1) +
  two(now.getDate()) +
  '-' +
  two(now.getHours()) +
  two(now.getMinutes()) +
  two(now.getSeconds())

/**
 * ⌘W(Ctrl+W)는 탭 닫기 — Tauri 판 메뉴에 창 닫기가 없어 키가 웹뷰로 온다(Electron 판은 main 이 가로챘다).
 * macOS 는 ⌘, 그 밖은 Ctrl. 같이 누른 Alt·Shift·되풀이·한글 조합 중은 아니다
 */
export const isCloseTabKey = (e: KeyboardEvent, mac: boolean): boolean => {
  if (e.repeat || e.isComposing || e.code !== 'KeyW' || e.altKey || e.shiftKey) return false
  return mac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey
}

const isMac = (): boolean => /Mac/i.test(navigator.userAgent)

export const diagnosticsApi = {
  reportError: (report) => commands.diagnosticsReportError(report),
  openLogsFolder: () => commands.diagnosticsOpenLogsFolder(),
  exportDiagnostics: () => {
    const t = getT().diagnostics
    return commands
      .diagnosticsExport({ title: t.exportTitle, fileName: t.exportFileName(stamp(new Date())) })
      .catch(rethrow)
  },
  getDiagnosticsState: () => commands.diagnosticsGetState(),
  setDeveloperMode: (on) => {
    const t = getT().diagnostics
    return commands
      .diagnosticsSetDeveloperMode(on, {
        title: t.developerModeConfirmTitle,
        detail: t.developerModeConfirmDetail,
        confirm: t.developerModeConfirm,
        cancel: t.cancel
      })
      .catch(rethrow)
  },
  openDevTools: () => commands.diagnosticsOpenDevtools().then(() => undefined, rethrow),
  onCloseCurrentTab: (listener) => {
    const onKey = (e: KeyboardEvent): void => {
      if (!isCloseTabKey(e, isMac())) return
      e.preventDefault()
      listener()
    }
    window.addEventListener('keydown', onKey, true)
    return () => window.removeEventListener('keydown', onKey, true)
  }
} satisfies Pick<
  AppApi,
  | 'reportError'
  | 'openLogsFolder'
  | 'exportDiagnostics'
  | 'getDiagnosticsState'
  | 'setDeveloperMode'
  | 'openDevTools'
  | 'onCloseCurrentTab'
>
