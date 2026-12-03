// 파일 트리 편집 어댑터(플랜 s31) — 새 노트·새 폴더·이름 바꾸기·옮기기·휴지통.
// 이름 규칙은 Rust doki-vault 가 하고 실패는 종류로 온다 — 문장은 여기서 사전으로(옛 판 main 이 내던 문장과 같은 키).
// 기본 이름('제목 없음'·'새 폴더')도 사전 값이라 부를 때 실어 보낸다
import type { AppApi } from '../../../../shared/ipc-contract'
import { commands, type TreeEditError, type TreeEditFailure } from '../../../../shared/ipc/bindings'
import { DETAIL_MARK } from '../../../../shared/engine-failure'
import { getT } from '../i18n'

const isFailure = (e: unknown): e is TreeEditFailure =>
  typeof e === 'object' &&
  e !== null &&
  'kind' in e &&
  typeof (e as TreeEditFailure).kind === 'string'

/** 규칙 실패 → 문장. `io` 는 명령이 `failed` 로 바꿔 보내지만, 오면 그 작업의 앞말로 */
const ruleText = (why: TreeEditError, failedText: string): string => {
  const t = getT().vaultMain
  switch (why.kind) {
    case 'name-rule':
      return t.nameRule
    case 'name-taken':
      return t.nameTaken(why.name)
    case 'no-note-here':
      return t.noNoteHere
    case 'no-folder-here':
      return t.noFolderHere
    case 'entry-invalid':
      return t.entryInvalid
    case 'entry-missing':
      return t.entryMissing
    case 'raw-locked':
      return t.rawLocked
    case 'top-locked':
      return t.topLocked
    case 'rules-locked':
      return t.rulesLocked
    case 'no-move-into-raw':
      return t.noMoveIntoRaw
    case 'no-move-there':
      return t.noMoveThere
    case 'no-move-into-self':
      return t.noMoveIntoSelf
    case 'move-taken':
      return t.moveTaken(why.name)
    case 'io':
      return `${failedText}${DETAIL_MARK}${why.detail}`
  }
}

/** 실패 → 화면 문장. `failed` 는 작업마다 다른 앞말(`failedText`)에 원문을 접어 붙인다 */
const failureText = (e: unknown, failedText: string): string => {
  const t = getT()
  if (!isFailure(e)) return `${failedText}${DETAIL_MARK}${String(e)}`
  switch (e.kind) {
    case 'no-vault':
      return t.common.noVault
    case 'ai-writing':
      return t.mainErrors.aiWriting
    case 'ingest-writing':
      return t.mainErrors.ingestWriting
    case 'refused':
      return ruleText(e.why, failedText)
    case 'failed':
      return `${failedText}${DETAIL_MARK}${e.detail}`
  }
}

const attempt = async <T>(
  run: () => Promise<T>,
  failedText: () => string
): Promise<T | { error: string }> => {
  try {
    return await run()
  } catch (e) {
    return { error: failureText(e, failedText()) }
  }
}

export const treeApi = {
  createVaultNote: (folder, name) =>
    attempt(
      async () => ({
        rel: await commands.vaultCreateNote(folder, name ?? null, getT().vaultMain.untitled)
      }),
      () => getT().wikiMain.createFailed
    ),
  createVaultFolder: (parent, name) =>
    attempt(
      async () => ({
        rel: await commands.vaultCreateFolder(parent, name ?? null, getT().vaultMain.newFolder)
      }),
      () => getT().wikiMain.createFailed
    ),
  renameVaultEntry: (rel, name, nameHasExt) =>
    attempt(
      async () => ({ rel: await commands.vaultRenameEntry(rel, name, nameHasExt === true) }),
      () => getT().wikiMain.renameFailed
    ),
  moveVaultEntry: (rel, toFolder) =>
    attempt(
      async () => ({ rel: await commands.vaultMoveEntry(rel, toFolder) }),
      () => getT().wikiMain.renameFailed
    ),
  trashVaultEntry: (rel) =>
    attempt(
      async () => {
        await commands.vaultTrashEntry(rel)
        return { ok: true as const }
      },
      () => getT().wikiMain.trashFailed
    )
} satisfies Pick<
  AppApi,
  | 'createVaultNote'
  | 'createVaultFolder'
  | 'renameVaultEntry'
  | 'moveVaultEntry'
  | 'trashVaultEntry'
>
