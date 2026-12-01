// 문서 곁기능 어댑터(플랜 s32) — 북마크·첨부·템플릿 목록·체크박스 수·Base(.base) 보기.
// 실패는 종류로 오고 문장은 여기서 사전으로(옛 판 main 이 내던 문장과 같은 키).
// 첨부 바이트는 base64 로 보낸다(JSON 숫자 배열은 20MB 에서 느리다). Base 의 식·필터·뷰 계산은 화면 쪽
// `shared/bases` 가 하고(문장이 사전과 한 몸이다) Rust 는 `.base` 원문과 보관함 노트의 속성만 모아 준다
import type { AppApi } from '../../../../shared/ipc-contract'
import { commands, type DocExtraError, type DocExtraFailure } from '../../../../shared/ipc/bindings'
import { evaluateBase, type BaseTable } from '../../../../shared/bases/evaluate'
import { DETAIL_MARK } from '../../../../shared/engine-failure'
import { getT } from '../i18n'

const isFailure = (e: unknown): e is DocExtraFailure =>
  typeof e === 'object' &&
  e !== null &&
  'kind' in e &&
  typeof (e as DocExtraFailure).kind === 'string'

/** 규칙 실패 → 문장. `io` 는 명령이 `failed` 로 바꿔 보내지만, 오면 그 작업의 앞말로 */
const ruleText = (why: DocExtraError, failedText: string): string => {
  const t = getT()
  switch (why.kind) {
    case 'bookmark-only-vault':
      return t.wikiMain.bookmarkOnlyVault
    case 'bookmarks-unreadable':
      return t.vaultMain.bookmarksUnreadable
    case 'attach-empty':
      return t.vaultMain.emptyFile
    case 'attach-too-big':
      return t.vaultMain.attachTooBig
    case 'base-invalid':
      return t.vaultMain.baseInvalid
    case 'base-missing':
      return t.vaultMain.baseMissing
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
    case 'bad-path':
      return t.mainErrors.badPath
    case 'bad-request':
      return t.mainErrors.badRequest
    case 'refused':
      return ruleText(e.why, failedText)
    case 'failed':
      return `${failedText}${DETAIL_MARK}${e.detail}`
  }
}

/** 바이트 → base64 — 한 번에 큰 배열을 펼치면 인자 수 상한에 걸려 조각내 만든다 */
const toBase64 = (bytes: Uint8Array): string => {
  const CHUNK = 0x8000
  let binary = ''
  for (let at = 0; at < bytes.length; at += CHUNK) {
    binary += String.fromCharCode(...bytes.subarray(at, at + CHUNK))
  }
  return btoa(binary)
}

export const docExtrasApi = {
  listBookmarks: () => commands.vaultListBookmarks(),
  toggleBookmark: async (rel) => {
    try {
      return { bookmarks: await commands.vaultToggleBookmark(rel) }
    } catch (e) {
      return { error: failureText(e, getT().wikiMain.bookmarkFailed) }
    }
  },
  saveAttachment: async (name, bytes) => {
    try {
      return { rel: await commands.wikiSaveAttachment(name, toBase64(bytes)) }
    } catch (e) {
      return { error: failureText(e, getT().wikiMain.attachFailed) }
    }
  },
  listTemplates: () => commands.wikiListTemplates(),
  checkboxCounts: (rels) => commands.wikiCheckboxCounts(rels),
  readBase: async (rel): Promise<BaseTable> => {
    try {
      const source = await commands.vaultReadBase(rel)
      const table = evaluateBase(source.text, source.notes)
      return source.truncated ? { ...table, truncated: source.truncated } : table
    } catch (e) {
      return { views: [], error: failureText(e, getT().vaultMain.baseMissing) }
    }
  }
} satisfies Pick<
  AppApi,
  | 'listBookmarks'
  | 'toggleBookmark'
  | 'saveAttachment'
  | 'listTemplates'
  | 'checkboxCounts'
  | 'readBase'
>
