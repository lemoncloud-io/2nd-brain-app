// 보관함 도메인 어댑터 — 열기·최근·파일 트리·문서 읽기/저장·편집 잠금·변경 알림(플랜 s07),
// 만들기·첫 실행 보관함(이 컴퓨터만)·보관함으로 쓰기·문서 기록(s08).
// Rust 는 오류를 code 로 주고, 화면 문구는 여기서 사전으로 만든다 — Electron 판 main 이 내던 문장과 같은 키다
import type { AppApi, VaultStatus } from '../../../../shared/ipc-contract'
import { APP_CHANNELS } from '../../../../shared/ipc-contract'
import {
  commands,
  type CommandError,
  type EditLock,
  type SetupFailure,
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
    case 'history-failed':
      return `${t.wikiMain.historyFailed}${DETAIL_MARK}${error.detail}`
    case 'version-missing':
      return t.wikiMain.versionMissing
    case 'version-failed':
      return `${t.wikiMain.versionFailed}${DETAIL_MARK}${error.detail}`
    case 'list-failed':
      return `${t.wikiMain.listFailed}${DETAIL_MARK}${error.detail}`
    case 'docs-failed':
      return `${t.wikiMain.docsFailed}${DETAIL_MARK}${error.detail}`
    case 'tags-failed':
      return `${t.wikiMain.tagsFailed}${DETAIL_MARK}${error.detail}`
    case 'search-failed':
      return `${t.wikiMain.searchFailed}${DETAIL_MARK}${error.detail}`
    case 'graph-failed':
      return `${t.wikiMain.graphFailed}${DETAIL_MARK}${error.detail}`
    case 'mentions-failed':
      return `${t.wikiMain.mentionsFailed}${DETAIL_MARK}${error.detail}`
    case 'cli-not-installed':
      return t.engineMain.cli.notInstalled(error.detail)
    case 'cli-spawn-failed': {
      // 첫 줄은 엔진 이름, 나머지는 원문(후보 경로: 오류)
      const at = error.detail.indexOf('\n')
      return at < 0
        ? t.engineMain.cli.spawnFailed(error.detail, '')
        : t.engineMain.cli.spawnFailed(error.detail.slice(0, at), error.detail.slice(at + 1))
    }
    case 'login-needed':
      return t.engineMain.loginNeeded(error.detail)
    case 'login-failed':
      return `${t.engineMain.unknownError}${DETAIL_MARK}${error.detail}`
    // 옛 판처럼 CLI 원문 그대로 — 무엇이 막혔는지는 CLI 가 가장 잘 안다
    case 'logout-failed':
      return error.detail
    case 'export-failed':
      return `${t.diagnostics.exportFailed}${DETAIL_MARK}${error.detail}`
    case 'developer-mode-off':
      return `${t.diagnostics.devToolsFailed}${DETAIL_MARK}developer mode is off`
    case 'devtools-failed':
      return `${t.diagnostics.devToolsFailed}${DETAIL_MARK}${error.detail}`
    case 'mini-app-missing':
      return `${t.miniApp.missing}${DETAIL_MARK}${error.detail}`
    case 'mini-app-open-failed':
      return `${t.miniApp.openFailed}${DETAIL_MARK}${error.detail}`
  }
}

/** 실패를 AppApi 의 `{ error }` 모양으로 */
export const orError = async <T>(run: () => Promise<T>): Promise<T | { error: string }> => {
  try {
    return await run()
  } catch (e) {
    return { error: vaultErrorText(e) }
  }
}

/** 만들기·보관함으로 쓰기가 안 된 이유 → 사전 문장(Electron 판처럼 뒤에 폴더) */
const setupText = (reason: SetupFailure, dir: string): string => {
  const t = getT().vaultMain
  const text = ((): string => {
    switch (reason.kind) {
      case 'no-folder':
        return t.noFolder
      case 'empty-only':
        return t.emptyOnly
      case 'no-skeleton':
        return t.noSkeleton(reason.path)
      case 'unknown-template':
        return t.unknownTemplate(reason.name)
      case 'template-no-file':
        return t.templateNoFile(reason.path)
      case 'template-no-placeholder':
        return t.templateNoPlaceholder(reason.path)
      case 'seed-failed':
        return t.seedFailed
      case 'already-vault':
        return t.alreadyVault
      case 'adopt-failed':
        return t.adoptFailed
    }
  })()
  return `${text} (${dir})`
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
  else if (s.error?.code === 'setup-failed') status.error = setupText(s.error.reason, s.error.dir)
  else if (s.error?.code === 'pick-adopt-first') status.error = t.pickAdoptFirst
  else if (s.error?.code === 'parent-failed') status.error = t.parentFailed(s.error.path)
  if (s.adopted) status.adopted = s.adopted
  if (s.starter) status.starter = s.starter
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
  openVaultRecent: (dir) => statusOr(() => commands.vaultOpenRecent(dir)),
  createVault: (template) => statusOr(() => commands.vaultCreate(template ?? null)),
  // GitHub 템플릿으로 만들기는 로그인·저장소 만들기와 함께 s19 — 그 전까지 이 컴퓨터에만 만드는 길만
  createStarterVault: (opts) =>
    opts.github
      ? Promise.reject(new Error('not-ported: createStarterVault({ github: true })'))
      : statusOr(() => commands.vaultCreateStarter(opts.pickParent === true)),
  adoptVault: () => statusOr(() => commands.vaultAdopt()),
  adoptPreview: () => commands.vaultAdoptPreview()
} satisfies Pick<
  AppApi,
  | 'getVaultStatus'
  | 'openVault'
  | 'openVaultRecent'
  | 'createVault'
  | 'createStarterVault'
  | 'adoptVault'
  | 'adoptPreview'
>

export const wikiApi = {
  listVaultTree: () => orError(() => commands.vaultListTree()),
  readWikiPage: (rel) =>
    orError(async () => {
      const { text, hash } = await commands.wikiReadPage(rel)
      // 파싱은 공유 순수 함수 그대로 — Electron 판 main 이 하던 것을 렌더러가 한다. Rust doki-wiki 도 같은 답을 내지만
      // (tests/search_parity.rs) 열린 문서 하나는 받은 글로 바로 파싱해 IPC 를 한 번 아낀다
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
  onWikiChanged: (listener) => subscribe<string[]>(APP_CHANNELS.wikiChanged, listener),
  docHistory: (rel) => orError(() => commands.wikiDocHistory(rel)),
  docAt: (rel, rev) => orError(async () => ({ text: await commands.wikiDocAt(rel, rev) }))
} satisfies Pick<
  AppApi,
  | 'listVaultTree'
  | 'readWikiPage'
  | 'writeWikiPage'
  | 'writeTextFile'
  | 'getEditLock'
  | 'onWikiChanged'
  | 'docHistory'
  | 'docAt'
>
