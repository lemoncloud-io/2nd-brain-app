// 앱 업데이트 어댑터(플랜 s36) — 상태는 Rust 가 종류(kind)로 주고 화면이 그 종류로 문장을 만든다(어댑터에 문장 없음).
// 확인·받기·설치의 결과는 확인 명령의 반환이 아니라 상태 푸시로 온다 — 실패도 던지지 않고 failed 상태로 남는다
import { APP_CHANNELS, type AppApi } from '../../../../shared/ipc-contract'
import { commands } from '../../../../shared/ipc/bindings'
import type { UpdateState } from '../../../../shared/ipc-contract'
import { subscribe } from './core'

export const updateApi = {
  getUpdateState: () => commands.updateGetState(),
  checkUpdate: () => commands.updateCheck(),
  installUpdate: () => commands.updateInstall(),
  onUpdateChanged: (listener) => subscribe<UpdateState>(APP_CHANNELS.updateChanged, listener)
} satisfies Pick<AppApi, 'getUpdateState' | 'checkUpdate' | 'installUpdate' | 'onUpdateChanged'>
