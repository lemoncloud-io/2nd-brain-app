// 보관함 미니앱 어댑터(플랜 s22) — 목록·창 열기는 Rust doki-miniapp·src-tauri miniapp. 실패는 종류로 오고 문장은 사전에서
import type { AppApi, MiniAppEntry } from '../../../../shared/ipc-contract'
import { commands } from '../../../../shared/ipc/bindings'
import { vaultErrorText } from './vault'

export const miniAppApi = {
  listMiniApps: (): Promise<MiniAppEntry[]> => commands.miniappList(),
  openMiniApp: (id: string): Promise<void> =>
    commands.miniappOpen(id).then(
      () => undefined,
      (err: unknown) => {
        throw new Error(vaultErrorText(err))
      }
    )
} satisfies Pick<AppApi, 'listMiniApps' | 'openMiniApp'>
