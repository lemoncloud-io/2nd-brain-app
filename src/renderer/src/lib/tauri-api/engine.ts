// 엔진 CLI 도메인 어댑터 — 상태·설정·로그인·설치·로그아웃·계정 사용량(플랜 s11).
// Rust 는 못 찾은 사유·실패 종류를 종류로 주고, 화면 문구는 여기서 사전으로 만든다(Electron 판 main 이 내던 문장과 같은 키)
import type {
  AppApi,
  EngineEvent,
  EngineStatus,
  InstallResult
} from '../../../../shared/ipc-contract'
import { APP_EVENTS } from './events'
import {
  commands,
  type CliInfo,
  type EngineEvent as RustEngineEvent,
  type EngineSettings as RustEngineSettings,
  type EngineStatus as RustEngineStatus,
  type InstallResult as RustInstallResult,
  type Phase
} from '../../../../shared/ipc/bindings'
import { DETAIL_MARK, layeredFailure } from '../../../../shared/engine-failure'
import type { EngineSettings } from '../../../../shared/engine-settings'
import { getT } from '../i18n'
import { subscribe } from './core'
import { vaultErrorText } from './vault'

const cliOf = (cli: CliInfo): EngineStatus['cli'] => {
  if (!('missing' in cli) || cli.missing === undefined) {
    return { path: cli.path, version: cli.version }
  }
  const t = getT().engineMain.cli
  return {
    missing: true,
    reason:
      cli.kind === 'spawn-failed' ? t.spawnFailed(cli.label, cli.detail) : t.notInstalled(cli.label)
  }
}

/** Rust 상태 → AppApi 모양. 없는 값은 키째 뺀다(옛 판 `email?`·`unknown?: true`) */
export const toEngineStatus = (s: RustEngineStatus): EngineStatus => ({
  engine: s.engine,
  cli: cliOf(s.cli),
  auth: {
    loggedIn: s.auth.loggedIn,
    ...(s.auth.email ? { email: s.auth.email } : {}),
    ...(s.auth.authMethod ? { authMethod: s.auth.authMethod } : {}),
    ...(s.auth.unknown ? { unknown: true as const } : {})
  }
})

const toInstallResult = (r: RustInstallResult): InstallResult =>
  r.ok && r.version
    ? { ok: true, version: r.version }
    : { ok: false, reason: r.reason ?? 'exit', detail: r.detail }

const toEngineSettings = (s: RustEngineSettings): EngineSettings => ({
  engine: s.engine,
  ...(s.model ? { model: s.model } : {}),
  ...(s.draftModel ? { draftModel: s.draftModel } : {}),
  ...(s.effort ? { effort: s.effort } : {})
})

/** 거절을 옛 판처럼 문장 하나를 든 Error 로 — 화면은 message 를 보인다 */
const orThrow = async <T>(run: () => Promise<T>): Promise<T> => {
  try {
    return await run()
  } catch (e) {
    throw new Error(vaultErrorText(e))
  }
}

/** 앱이 알리는 단계 → 화면 이름 */
const phaseLabel = (phase: Phase): string => {
  const t = getT().ingestMain
  switch (phase) {
    case 'sync':
      return t.phaseSync
    case 'engine':
      return t.phaseEngine
    case 'write':
      return t.phaseWrite
    case 'draft':
      return t.phaseDraft
    case 'assemble':
      return t.phaseAssemble
  }
}

/** 원문이 있으면 칸막이 뒤에 접어 둔다 */
const withDetail = (text: string, detail: string): string =>
  detail.trim() === '' ? text : `${text}${DETAIL_MARK}${detail.trim()}`

/**
 * 원샷·채팅 진행 이벤트 → AppApi 모양. 실패 종류는 사전 문장으로 — engine 은 옛 판처럼
 * "사용자 문장 + 칸막이 + 원문"(layeredFailure), 결과 없이 끝남은 문장 + 접은 원문
 */
export const toEngineEvent = (e: RustEngineEvent): EngineEvent => {
  if (e.type === 'phase') {
    return {
      type: 'phase',
      label: phaseLabel(e.phase),
      ...(e.progress ? { progress: e.progress } : {})
    }
  }
  if (e.type !== 'fail') return e as EngineEvent
  const t = getT().engineMain
  switch (e.reason) {
    case 'engine':
      // codex 는 사유 없는 턴 실패도 낸다 — 옛 판처럼 알 수 없는 오류를 원문 자리에
      return { type: 'error', message: layeredFailure(e.detail || t.unknownError) }
    case 'ingest-running':
      return { type: 'error', message: t.ingestRunning }
    case 'timed-out':
      return { type: 'error', message: t.timedOut }
    case 'not-finished':
      return { type: 'error', message: `${t.notFinished}${DETAIL_MARK}${e.detail}` }
    case 'line-skipped':
      return { type: 'error', message: t.lineSkipped(e.detail) }
    case 'unreadable':
      return { type: 'error', message: `${t.unreadable}${DETAIL_MARK}${e.detail}` }
    // 켜 둔 채팅 세션(s15) — 옛 판 chat/session 이 내던 문장 + 접은 원문
    case 'session-died':
      return { type: 'error', message: withDetail(getT().chatSession.died, e.detail) }
    case 'session-busy':
      return { type: 'error', message: getT().chatSession.busy }
    case 'session-start-failed':
      return {
        type: 'error',
        message: withDetail(getT().chatSession.claudeStartFailed, e.detail)
      }
    case 'codex-update-required':
      return {
        type: 'error',
        message: withDetail(getT().chatSession.codexUpdateRequired, e.detail)
      }
  }
}

export const engineApi = {
  getEngineStatus: async () => toEngineStatus(await commands.engineGetStatus()),
  getEngineSettings: async () => toEngineSettings(await commands.engineGetSettings()),
  listEngineModels: (fresh) => orThrow(() => commands.engineListModels(fresh === true)),
  setEngineSettings: async (settings) =>
    toEngineSettings(
      await commands.engineSetSettings({
        engine: settings.engine,
        model: settings.model ?? null,
        draftModel: settings.draftModel ?? null,
        effort: settings.effort ?? null
      })
    ),
  startEngineLogin: () =>
    orThrow(async () => {
      await commands.engineStartLogin()
    }),
  installEngine: async () => toInstallResult(await commands.engineInstall()),
  onInstallEvent: (listener) => subscribe<string>(APP_EVENTS.installEvent, listener),
  logoutEngine: () => orThrow(async () => toEngineStatus(await commands.engineLogout())),
  getAccountUsage: (fresh) => commands.usageGetAccount(fresh === true)
} satisfies Pick<
  AppApi,
  | 'getEngineStatus'
  | 'getEngineSettings'
  | 'listEngineModels'
  | 'setEngineSettings'
  | 'startEngineLogin'
  | 'installEngine'
  | 'onInstallEvent'
  | 'logoutEngine'
  | 'getAccountUsage'
>
