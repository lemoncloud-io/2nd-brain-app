// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { messages } from '../../../../shared/i18n'
import { DETAIL_MARK } from '../../../../shared/engine-failure'
import { lintApi, mergeFailureText } from './lint'
import { clearEngineLimit, engineLimit } from '../engine-limit'
import { toUserError } from '../user-error'

const ko = messages('ko')

const side = (rel: string): { rel: string; title: string; text: string; hash: string } => ({
  rel,
  title: rel,
  text: '# x\n',
  hash: 'h'
})

describe('Tauri AI 점검·합치기 어댑터', () => {
  let replies: Record<string, (args: Record<string, unknown>) => unknown>

  beforeEach(() => {
    replies = {}
    mockIPC((cmd, args) => {
      const reply = replies[cmd]
      if (!reply) throw new Error(`unexpected ${cmd}`)
      return reply((args ?? {}) as Record<string, unknown>)
    })
  })

  afterEach(() => clearMocks())

  it('[ux-1207] 점검 — 발견은 그대로, AI 답을 못 읽은 것(끊김·알아볼 수 없음)만 unparsed 사전 문장', async () => {
    const findings = [
      {
        kind: 'duplicate',
        severity: 'high',
        title: 't',
        rel: 'wiki/a.md',
        rel2: 'wiki/b.md',
        detail: 'd'
      }
    ]
    replies['lint_ai_run'] = () => ({ status: 'found', findings })
    expect(await lintApi.lintAiRun()).toEqual({ status: 'found', findings })
    replies['lint_ai_run'] = () => ({ status: 'unparsed', reason: { kind: 'cut-off' } })
    expect(await lintApi.lintAiRun()).toEqual({ status: 'unparsed', reason: ko.lintMain.cutOff })
    replies['lint_ai_run'] = () => ({ status: 'unparsed', reason: { kind: 'unreadable' } })
    expect(await lintApi.lintAiRun()).toEqual({
      status: 'unparsed',
      reason: ko.lintMain.unreadable
    })
    replies['lint_ai_pages'] = () => 12
    expect(await lintApi.lintAiPages()).toBe(12)
  })

  it('[ux-1207] 점검 — 답을 못 읽은 것 말고는 "다시 점검하면 돼요" 가 아니라 실패 종류 문장으로 거절한다', async () => {
    replies['lint_ai_run'] = () => ({ status: 'unparsed', reason: { kind: 'busy' } })
    await expect(lintApi.lintAiRun()).rejects.toThrow(ko.vaultMain.busyLint)
    replies['lint_ai_run'] = () => ({
      status: 'unparsed',
      reason: { kind: 'cli', code: 'login-needed', detail: 'Claude' }
    })
    await expect(lintApi.lintAiRun()).rejects.toThrow(ko.engineMain.loginNeeded('Claude'))
    replies['lint_ai_run'] = () => ({
      status: 'unparsed',
      reason: { kind: 'engine', reason: 'timed-out', detail: '' }
    })
    await expect(lintApi.lintAiRun()).rejects.toThrow(ko.engineMain.timedOut)
    replies['lint_ai_run'] = () => ({ status: 'unparsed', reason: { kind: 'no-vault' } })
    await expect(lintApi.lintAiRun()).rejects.toThrow(ko.common.noVault)
    // 명령 자체가 거절돼도(보관함 없음 등) 같은 길 — 못 읽은 답으로 감추지 않는다
    replies['lint_ai_run'] = () => {
      throw { code: 'no-vault', detail: '' }
    }
    await expect(lintApi.lintAiRun()).rejects.toThrow(ko.common.noVault)
  })

  it('[ux-1207] 점검 — 명령 거절 꼴이 아닌 오류는 "저장하지 못했어요" 로 바꾸지 않고 그대로 넘긴다', async () => {
    replies['lint_ai_run'] = () => {
      throw new Error('fake backend: lint_ai_run is not faked')
    }
    const error = await lintApi.lintAiRun().then(
      () => null,
      (e: unknown) => e
    )
    // 점검 칸이 "AI 점검을 마치지 못했어요" + 접은 원문으로 그린다
    expect(toUserError(error, ko.lintView.ai.failed)).toEqual({
      text: ko.lintView.ai.failed,
      detail: expect.stringContaining('lint_ai_run is not faked')
    })
  })

  it('[ux-1207] 점검 — 사용량 한도로 거절해도 화면 오류 줄을 거치면 한도를 기억한다', async () => {
    clearEngineLimit()
    replies['lint_ai_run'] = () => ({
      status: 'unparsed',
      reason: {
        kind: 'engine',
        reason: 'engine',
        detail: 'Claude AI usage limit reached|1758067200'
      }
    })
    const error = await lintApi.lintAiRun().then(
      () => null,
      (e: unknown) => e
    )
    expect(error).toBeInstanceOf(Error)
    // 점검 칸(lint-view)이 잡은 실패를 문장으로 바꾸는 길 — 원문이 남아 있어야 한도·해제 시각을 읽는다
    toUserError(error, ko.lintView.ai.failed)
    expect(engineLimit()).toEqual({ at: 1758067200 * 1000 })
    clearEngineLimit()
  })

  it('합치기 제안·받기·되돌리기 — 성공은 옛 모양, 실패는 할 일이 다른 문장', async () => {
    const proposal = { keep: side('wiki/a.md'), drop: side('wiki/b.md'), edits: [], body: '# a\n' }
    replies['merge_propose'] = (args) => {
      expect(args).toEqual({ relA: 'wiki/a.md', relB: 'wiki/b.md' })
      return { status: 'proposed', proposal }
    }
    expect(await lintApi.mergePropose('wiki/a.md', 'wiki/b.md')).toEqual(proposal)
    replies['merge_propose'] = () => ({
      status: 'failed',
      reason: { kind: 'page-gone', name: 'b' }
    })
    expect(await lintApi.mergePropose('wiki/a.md', 'wiki/b.md')).toEqual({
      error: ko.wikiMain.pageGone('b')
    })

    const input = {
      keep: 'wiki/a.md',
      drop: 'wiki/b.md',
      body: '# a\n',
      keepHash: 'h',
      dropHash: 'h'
    }
    replies['merge_apply'] = (args) => {
      expect(args).toEqual({ input })
      return { status: 'merged', commit: 'c0ffee', edited: 2 }
    }
    expect(await lintApi.mergeApply(input)).toEqual({ ok: true, commit: 'c0ffee', edited: 2 })
    replies['merge_apply'] = () => ({ status: 'failed', reason: { kind: 'draft-pending' } })
    expect(await lintApi.mergeApply(input)).toEqual({
      error: ko.mainErrors.draftPending(ko.mainErrors.thenMerge)
    })

    replies['merge_undo'] = () => ({ status: 'undone' })
    expect(await lintApi.mergeUndo('c0ffee')).toEqual({ ok: true })
    replies['merge_undo'] = () => ({ status: 'failed', reason: { kind: 'ingest-busy' } })
    expect(await lintApi.mergeUndo('c0ffee')).toEqual({
      error: ko.mainErrors.ingestBusyThen(ko.mainErrors.thenUndo)
    })
  })

  it('파일·git 실패는 앞말 + 접은 원문 + 돌리지 못한 파일', () => {
    expect(
      mergeFailureText({ kind: 'failed', detail: 'disk full', unrestored: ['wiki/a.md'] }, 'apply')
    ).toBe(
      `${ko.wikiMain.mergeFailed}${DETAIL_MARK}disk full\n${ko.wikiMain.unrestored}: wiki/a.md`
    )
    expect(mergeFailureText({ kind: 'alias-failed', why: 'not-map' }, 'propose')).toBe(
      `${ko.wikiMain.proposeFailed}${DETAIL_MARK}${ko.wiki.mergeAliasFailed(ko.wiki.frontmatterNotMapFix)}`
    )
    expect(mergeFailureText({ kind: 'locked', holder: 'note' }, 'apply')).toBe(
      ko.vaultMain.busyNote
    )
  })
})
