// 경로 하나를 자료로 넣기 — 자료 탭과 채팅이 같이 쓴다. 경로는 고르기 창이나 창에 놓기에서만 온다(웹뷰 파일 객체에는 경로가 없다)
import type { AddResult } from '../../../shared/ipc-contract'
import { getT } from './i18n'
import { toUserError } from './user-error'

/** 절대 경로 대신 파일 이름만 — 저장 위치는 사용자가 알 필요가 없다 */
export const fileName = (path: string): string => path.split(/[\\/]/).at(-1) ?? path

/** 거절되면 던지지 않고 실패 결과로 — 여러 파일을 넣을 때 하나가 실패해도 나머지를 이어 넣는다 */
export const clipPath = (path: string): Promise<AddResult> =>
  window.api.clipFile(path).catch((error: unknown): AddResult => ({
    ok: false,
    reason: toUserError(error, getT().sources.clip.failed).text
  }))
