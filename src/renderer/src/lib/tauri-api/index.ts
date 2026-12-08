// Tauri 판 window.api — 도메인 어댑터를 모으고, 아직 옮기지 않은 메서드는 not-ported 로 실패시킨다.
// 도메인이 옮겨질 때마다 그 어댑터를 PORTED 에 더한다(플랜 s06~s23)
import type { AppApi } from '../../../../shared/ipc-contract'
import { appApi, settingsApi } from './app'
import { chatApi } from './chat'
import { chatExtrasApi } from './chat-extras'
import { clipApi } from './clip'
import { isTauri } from './core'
import { diagnosticsApi } from './diagnostics'
import { docExtrasApi } from './doc-extras'
import { engineApi } from './engine'
import { ingestApi } from './ingest'
import { lintApi } from './lint'
import { mcpSettingsApi } from './mcp'
import { launchApi } from './launch'
import { miniAppApi } from './miniapp'
import { noteApi } from './note'
import { openApi, watchDrops } from './open'
import { prReviewApi } from './pr-review'
import { reviewApi } from './review'
import { vaultApi, wikiApi } from './vault'
import { vaultExtrasApi } from './vault-extras'
import { syncApi } from './sync'
import { teamRepoApi } from './team-repo'
import { treeApi } from './tree'
import { updateApi } from './update'
import { webApi } from './web'
import { searchApi } from './wiki'

export { isTauri } from './core'

/** 옮긴 메서드 — 대조 테스트(ported.test.ts)가 AppApi 와 견준다 */
export const PORTED: Partial<AppApi> = {
  ...appApi,
  ...settingsApi,
  ...chatApi,
  ...chatExtrasApi,
  ...clipApi,
  ...diagnosticsApi,
  ...docExtrasApi,
  ...engineApi,
  ...ingestApi,
  ...lintApi,
  ...mcpSettingsApi,
  ...miniAppApi,
  ...launchApi,
  ...noteApi,
  ...openApi,
  ...prReviewApi,
  ...reviewApi,
  ...vaultApi,
  ...vaultExtrasApi,
  ...wikiApi,
  ...searchApi,
  ...syncApi,
  ...teamRepoApi,
  ...treeApi,
  ...updateApi,
  ...webApi
}

const reported = new Set<string>()

/**
 * 옮기지 않은 메서드 — 구독은 아무것도 안 하는 해제 함수, 나머지는 거절된 promise.
 * 호출하는 쪽이 거절을 삼키는 곳(오류 보고·창 닫기·외부 링크)이 있어 이름마다 한 번 콘솔에 남긴다
 */
const notPorted = (name: string): unknown => {
  const report = (): void => {
    if (reported.has(name)) return
    reported.add(name)
    console.error(`[tauri-api] not-ported: ${name}`)
  }
  return name.startsWith('on')
    ? () => {
        report()
        return () => undefined
      }
    : () => {
        report()
        return Promise.reject(new Error(`not-ported: ${name}`))
      }
}

export const createTauriApi = (): AppApi => {
  // 끌어다 놓은 파일의 경로는 Tauri 놓기 이벤트에만 있다 — 창이 뜰 때부터 듣고 놓인 자리의 칸(data-drop-zone)으로 보낸다
  if (isTauri()) watchDrops()
  return proxied()
}

const proxied = (): AppApi =>
  // 옮긴 메서드의 모양은 도메인 파일의 satisfies 가 이미 확인했다 — 여기 단언은 아직 비어 있는 나머지 몫이다
  new Proxy(PORTED, {
    get: (target, key) => {
      if (typeof key !== 'string' || key === 'then') return undefined
      return key in target ? target[key as keyof AppApi] : notPorted(key)
    }
  }) as AppApi
