// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { messages } from '../../../../shared/i18n'
import { CLIP_FILE_TYPES } from '../../../../shared/ipc-contract'
import type { ClipRefusal } from '../../../../shared/ipc/bindings'
import { clipRefusalText } from './clip'
import { createTauriApi } from './index'

const ko = messages('ko')
type Reply = (args: Record<string, unknown>) => unknown

describe('Tauri 자료 넣기 어댑터', () => {
  let replies: Record<string, Reply>

  beforeEach(() => {
    replies = {}
    mockIPC((cmd, args) => {
      const reply = replies[cmd]
      if (!reply) throw new Error(`unexpected ${cmd}`)
      return reply((args ?? {}) as Record<string, unknown>)
    })
  })

  afterEach(() => clearMocks())

  it('넣은 파일·주소는 경로로, 거절은 Electron 판과 같은 사전 문장으로', async () => {
    const seen: unknown[] = []
    replies['clip_file'] = (args) => {
      seen.push(args.path)
      return { status: 'added', path: '/v/Clippings/2026-11-30-report.md' }
    }
    replies['clip_url'] = (args) => {
      seen.push(args.url)
      return { status: 'refused', reason: { kind: 'busy', activity: 'ingest' } }
    }
    const api = createTauriApi()
    expect(await api.clipFile('/tmp/report.docx')).toEqual({
      ok: true,
      path: '/v/Clippings/2026-11-30-report.md'
    })
    expect(await api.clipUrl('https://example.com/')).toEqual({
      ok: false,
      reason: ko.vaultMain.clipIngest
    })
    expect(seen).toEqual(['/tmp/report.docx', 'https://example.com/'])
  })

  it('명령이 실패하면 저장 실패 문장 — 화면은 AddResult 만 받는다', async () => {
    replies['clip_file'] = () => {
      throw { code: 'save-failed', detail: 'task panicked' }
    }
    const result = await createTauriApi().clipFile('/tmp/a.md')
    expect(result.ok).toBe(false)
  })

  it.each<[ClipRefusal, string]>([
    [{ kind: 'no-vault' }, ko.common.noVault],
    [{ kind: 'read-only-folder' }, ko.vaultMain.readOnlyFolder],
    [{ kind: 'busy', activity: 'finalize' }, ko.vaultMain.clipFinalize],
    [{ kind: 'busy', activity: 'note' }, ko.vaultMain.clipNote],
    [{ kind: 'old-format', ext: '.xls' }, ko.clipMain.oldXls],
    [{ kind: 'old-format', ext: '.doc' }, ko.clipMain.oldDoc],
    [{ kind: 'old-format', ext: '.ppt' }, ko.clipMain.oldPpt],
    [
      { kind: 'unsupported', ext: '' },
      ko.clipMain.unsupported(ko.clipMain.noExtension, CLIP_FILE_TYPES.join('·'))
    ],
    [
      { kind: 'unsupported', ext: '.rtf' },
      ko.clipMain.unsupported('.rtf', CLIP_FILE_TYPES.join('·'))
    ],
    [{ kind: 'damaged', doc: 'hwp' }, ko.clipMain.damaged(ko.clipMain.hwpUnreadable)],
    [{ kind: 'damaged', doc: 'word' }, ko.clipMain.damaged(ko.clipMain.wordUnreadable)],
    [{ kind: 'damaged', doc: 'ppt' }, ko.clipMain.damaged(ko.clipMain.pptUnreadable)],
    [{ kind: 'page-too-big', megabytes: 10 }, ko.clipMain.pageTooBig(10)],
    [{ kind: 'inside' }, ko.clipMain.inside],
    [{ kind: 'unreachable', detail: 'dns' }, `${ko.clipMain.unreachable} (dns)`],
    [{ kind: 'http-failed', status: 404 }, ko.clipMain.httpFailed(404)],
    [{ kind: 'not-text', contentType: '' }, ko.clipMain.notText(ko.clipMain.unknownType)],
    [{ kind: 'not-text', contentType: 'image/png' }, ko.clipMain.notText('image/png')],
    [{ kind: 'zip-too-large' }, ko.clipMain.zipTooLarge],
    [{ kind: 'hwp3' }, ko.clipMain.hwp3]
  ])('%o → 문장', (reason, text) => {
    expect(clipRefusalText(reason)).toBe(text)
  })
})
