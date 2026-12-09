// 보관함 선언 도구 어댑터 — 목록·열기·도구 창·확인 답은 Rust launcher(src-tauri). 실패는 종류로 오고 문장은 사전에서
import type { AppApi, LaunchEvent, LaunchItem } from '../../../../shared/ipc-contract'
import { commands } from '../../../../shared/ipc/bindings'
import { getT } from '../i18n'
import { subscribe } from './core'
import { APP_EVENTS } from './events'
import { vaultErrorText } from './vault'

type Problems = ReturnType<typeof getT>['launch']['problem']

/** Rust 가 낸 실패 종류 → 화면 문장. 설정이 틀린 종류(주소·폴더·명령…)는 한 문장으로 묶는다 */
export const launchProblemText = (problem: string): string => {
  const p = getT().launch.problem
  return problem in p && problem !== 'other' ? p[problem as keyof Problems] : p.other
}

/** 값 없는 명령 — 실패는 화면 문장을 담은 Error 로 */
const voidCall = (call: Promise<unknown>): Promise<void> =>
  call.then(
    () => undefined,
    (err: unknown) => {
      throw new Error(vaultErrorText(err))
    }
  )

export const launchApi = {
  listLaunchers: (): Promise<LaunchItem[]> => commands.launchList(),
  openLauncher: (id: string, path?: string): Promise<void> =>
    voidCall(commands.launchOpen(id, path ?? null)),
  openToolWindow: (url: string, title: string): Promise<void> =>
    voidCall(commands.launchWindow(url, title)),
  answerLaunch: (requestId: number, allow: boolean): Promise<boolean> =>
    commands.launchAnswer(requestId, allow),
  onLaunchEvent: (listener: (event: LaunchEvent) => void): (() => void) =>
    subscribe<Omit<LaunchEvent, 'problemText'>>(APP_EVENTS.launchEvent, (event) =>
      listener({
        ...event,
        problemText: event.problem === null ? null : launchProblemText(event.problem)
      })
    )
} satisfies Pick<
  AppApi,
  'listLaunchers' | 'openLauncher' | 'openToolWindow' | 'answerLaunch' | 'onLaunchEvent'
>
