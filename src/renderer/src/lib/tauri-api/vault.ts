// 보관함 도메인 어댑터 — 열기·최근·파일 트리·문서 읽기/저장·편집 잠금·변경 알림(플랜 s07).
// Rust 는 오류를 code 로 주고, 화면 문구는 여기서 사전으로 만든다 — Electron 판 main 이 내던 문장과 같은 키다
import type { AppApi, VaultStatus } from '../../../../shared/ipc-contract'
import { APP_CHANNELS } from '../../../../shared/ipc-contract'
import {
  commands,
  type CommandError,
  type EditLock,
  type VaultStatus_Serialize
} from '../../../../shared/ipc/bindings'
import { DETAIL_MARK } from '../../../../shared/engine-failure'
import { parseWikiPage } from '../../../../shared/wiki/parse'
import { getT } from '../i18n'
import { subscribe } from './core'

const isCommandError = (e: unknown): e is CommandError =>
  typeof e === 'object' && e !== null && 'code' in e && typeof (e as CommandError).code === 'string'

const lockText = (lock: string): string => {
  const t = getT().vaultMain
  if (lock === 'finalize') return t.editFinalize
  if (lock === 'note') return t.editNote
  return t.editIngest
}

/** 명령 오류 → 화면 문장. 원문(detail)이 있으면 칸막이 뒤에 접어 둔다 */
export const vaultErrorText = (error: unknown): string => {
  const t = getT()
  if (!isCommandError(error)) return `${t.mainErrors.saveFailed}${DETAIL_MARK}${String(error)}`
  const then = t.mainErrors.thenSave
  switch (error.code) {
    case 'no-vault':
      return t.common.noVault
    case 'bad-path':
      return t.mainErrors.badPath
    case 'git-missing':
      return t.mainErrors.appDamaged
    case 'tree-failed':
      return t.wikiMain.treeFailed
    case 'page-unreadable':
      return t.wikiMain.pageUnreadable
    case 'md-only':
      return t.wikiMain.editMdOnly
    case 'text-only':
      return t.wikiMain.textOnly
    case 'edit-locked':
      return lockText(error.detail)
    case 'ingest-busy':
      return t.mainErrors.ingestBusyThen(then)
    case 'no-default-branch':
      return t.mainErrors.noDefaultBranch
    case 'draft-pending':
      return t.mainErrors.draftPending(then)
    case 'team-pending':
      return t.mainErrors.teamPending(then)
    case 'conflict-pending':
      return t.syncMain.conflictPending(then)
    case 'mid-merge':
      return t.syncMain.midMerge(then)
    case 'file-gone':
      return t.wikiMain.fileGone
    case 'file-changed':
      return t.wikiMain.fileChanged
    case 'save-failed':
    case 'settings-write':
      return `${t.mainErrors.saveFailed}${DETAIL_MARK}${error.detail}`
  }
}

/** 실패를 AppApi 의 `{ error }` 모양으로 */
const orError = async <T>(run: () => Promise<T>): Promise<T | { error: string }> => {
  try {
    return await run()
  } catch (e) {
    return { error: vaultErrorText(e) }
  }
}

/** Rust 상태 → AppApi 모양. 열기 실패 사유는 사전 문장으로 */
export const toVaultStatus = (s: VaultStatus_Serialize): VaultStatus => {
  const t = getT().vaultMain
  const status: VaultStatus = {
    vaultDir: s.vaultDir,
    valid: s.valid,
    missing: s.missing,
    recentVaults: s.recentVaults
  }
  if (s.kind) status.kind = s.kind
  if (s.error?.code === 'not-vault') {
    status.error =
      s.error.missing.length > 0
        ? t.notVault(s.error.missing.join('·'), s.error.dir)
        : t.openUnknown
  } else if (s.error?.code === 'not-recent') status.error = t.notRecent
  else if (s.error?.code === 'no-vault-dir') status.error = t.noVaultDir
  return status
}

/** 실패한 열기 — 상태를 다시 읽어 사유를 붙인다(Electron 판도 상태 + error 로 답했다) */
const statusOr = async (run: () => Promise<VaultStatus_Serialize>): Promise<VaultStatus> => {
  try {
    return toVaultStatus(await run())
  } catch (e) {
    return { ...toVaultStatus(await commands.vaultGetStatus()), error: vaultErrorText(e) }
  }
}

export const vaultApi = {
  getVaultStatus: async () => toVaultStatus(await commands.vaultGetStatus()),
  openVault: () => statusOr(() => commands.vaultOpen()),
  openVaultRecent: (dir) => statusOr(() => commands.vaultOpenRecent(dir))
} satisfies Pick<AppApi, 'getVaultStatus' | 'openVault' | 'openVaultRecent'>

export const wikiApi = {
  listVaultTree: () => orError(() => commands.vaultListTree()),
  readWikiPage: (rel) =>
    orError(async () => {
      const { text, hash } = await commands.wikiReadPage(rel)
      // 파싱은 공유 순수 함수 그대로 — Electron 판 main 이 하던 것을 렌더러가 한다(검색·위키 파싱 이행은 s09)
      return { page: parseWikiPage(rel, text), text, hash }
    }),
  writeWikiPage: (rel, text, baseHash) =>
    orError(async () => ({
      ok: true as const,
      hash: (await commands.wikiWritePage(rel, text, baseHash)).hash
    })),
  writeTextFile: (rel, text, baseHash) =>
    orError(async () => ({
      ok: true as const,
      hash: (await commands.vaultWriteText(rel, text, baseHash)).hash
    })),
  getEditLock: async () => {
    try {
      const lock: EditLock | null = await commands.wikiGetEditLock()
      return lock === null ? null : lockText(lock)
    } catch (e) {
      return vaultErrorText(e)
    }
  },
  onWikiChanged: (listener) => subscribe<string[]>(APP_CHANNELS.wikiChanged, listener)
} satisfies Pick<
  AppApi,
  | 'listVaultTree'
  | 'readWikiPage'
  | 'writeWikiPage'
  | 'writeTextFile'
  | 'getEditLock'
  | 'onWikiChanged'
>
