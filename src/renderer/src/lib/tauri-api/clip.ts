// 자료 넣기 어댑터 — 끌어다 놓은 파일·붙여 넣은 주소(플랜 s18).
// Rust 는 거절 이유를 종류로 주고, 화면 문장은 여기서 사전(clipMain.*·vaultMain.*)으로 만든다(Electron 판 main 이 내던 문장과 같은 키)
import type { AddResult, AppApi } from '../../../../shared/ipc-contract'
import { CLIP_FILE_TYPES } from '../../../../shared/ipc-contract'
import { commands, type ClipOutcome, type ClipRefusal } from '../../../../shared/ipc/bindings'
import { getT } from '../i18n'
import { vaultErrorText } from './vault'

/** 거절 이유 → 화면 문장 */
export const clipRefusalText = (r: ClipRefusal): string => {
  const t = getT()
  const c = t.clipMain
  switch (r.kind) {
    case 'no-vault':
      return t.common.noVault
    case 'read-only-folder':
      return t.vaultMain.readOnlyFolder
    case 'busy':
      return r.activity === 'ingest'
        ? t.vaultMain.clipIngest
        : r.activity === 'finalize'
          ? t.vaultMain.clipFinalize
          : t.vaultMain.clipNote
    case 'no-file-path':
      return c.noFilePath
    case 'no-url':
      return c.noUrl
    case 'old-format':
      return r.ext === '.xls' ? c.oldXls : r.ext === '.doc' ? c.oldDoc : c.oldPpt
    case 'unsupported':
      return c.unsupported(r.ext || c.noExtension, CLIP_FILE_TYPES.join('·'))
    case 'gone-after-drop':
      return c.goneAfterDrop
    case 'too-big':
      return c.tooBig
    case 'file-unreadable':
      return c.fileUnreadable
    case 'pdf-unreadable':
      return c.pdfUnreadable
    case 'pdf-no-text':
      return c.pdfNoText
    case 'damaged':
      return c.damaged(
        r.doc === 'hwp' ? c.hwpUnreadable : r.doc === 'word' ? c.wordUnreadable : c.pptUnreadable
      )
    case 'doc-images-only':
      return c.docImagesOnly
    case 'doc-no-text':
      return c.docNoText
    case 'xlsx-unreadable':
      return c.xlsxUnreadable
    case 'xlsx-empty':
      return c.xlsxEmpty
    case 'zip-too-large':
      return c.zipTooLarge
    case 'hwp3':
      return c.hwp3
    case 'bad-file-name':
      return c.badFileName
    case 'bad-title':
      return c.badTitle
    case 'not-web-address':
      return c.notWebAddress
    case 'silent':
      return c.silent
    case 'redirects':
      return c.redirects
    case 'page-too-big':
      return c.pageTooBig(r.megabytes)
    case 'timeout':
      return c.timeout
    case 'page-unreadable':
      return c.pageUnreadable
    case 'page-saving':
      return c.pageSaving
    case 'inside':
      return c.inside
    case 'unreachable':
      return `${c.unreachable} (${r.detail})`
    case 'http-failed':
      return c.httpFailed(r.status)
    case 'not-text':
      return c.notText(r.contentType || c.unknownType)
  }
}

const toAddResult = (o: ClipOutcome): AddResult =>
  o.status === 'added'
    ? { ok: true, path: o.path }
    : { ok: false, reason: clipRefusalText(o.reason) }

/** 명령 자체가 실패(작업 스레드가 죽음)하면 저장 실패 문장으로 — 화면은 AddResult 하나만 받는다 */
export const runClip = async (call: () => Promise<ClipOutcome>): Promise<AddResult> => {
  try {
    return toAddResult(await call())
  } catch (err) {
    return { ok: false, reason: vaultErrorText(err) }
  }
}

export const clipApi = {
  clipFile: (path) => runClip(() => commands.clipFile(path)),
  clipUrl: (url) => runClip(() => commands.clipUrl(url)),
  pickFiles: () => commands.clipPickFiles()
} satisfies Partial<AppApi>
