// 보관함 선언 도구 어댑터 — 목록·열기·확인 답은 Rust launcher(src-tauri). 실패는 종류로 오고 문장은 사전에서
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

export const launchApi = {
  listLaunchers: (): Promise<LaunchItem[]> => commands.launchList(),
  openLauncher: (id: string, path?: string): Promise<void> =>
    commands.launchOpen(id, path ?? null).then(
      () => undefined,
      (err: unknown) => {
        throw new Error(vaultErrorText(err))
      }
    ),
  answerLaunch: (requestId: number, allow: boolean): Promise<boolean> =>
    commands.launchAnswer(requestId, allow),
  onLaunchEvent: (listener: (event: LaunchEvent) => void): (() => void) =>
    subscribe<Omit<LaunchEvent, 'problemText'>>(APP_EVENTS.launchEvent, (event) =>
      listener({
        ...event,
        problemText: event.problem === null ? null : launchProblemText(event.problem)
      })
    )
} satisfies Pick<AppApi, 'listLaunchers' | 'openLauncher' | 'answerLaunch' | 'onLaunchEvent'>
