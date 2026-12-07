// AI 점검·같은 내용 합치기 어댑터(플랜 s20) — 점검 블록 풀기·합치기 계획·커밋은 Rust doki-lint 가 한다.
// 실패는 종류로 오고, 화면 문장은 여기서 사전으로 만든다(Electron 판 main 이 내던 문장과 같은 키)
import type { AppApi, SemanticLintResult } from '../../../../shared/ipc-contract'
import { APP_EVENTS } from './events'
import {
  commands,
  type EngineEvent as RustEngineEvent,
  type FailReason,
  type LintUnparsed,
  type MergeFailure,
  type SemanticLintResult_Serialize
} from '../../../../shared/ipc/bindings'
import { DETAIL_MARK } from '../../../../shared/engine-failure'
import { getT } from '../i18n'
import { subscribe } from './core'
import { toEngineEvent } from './engine'
import { busyText } from './ingest'
import { vaultErrorText } from './vault'

/** 엔진 실패 → 위키화 진행과 같은 문장 */
const engineFailText = (reason: FailReason, detail: string): string => {
  const event = toEngineEvent({ type: 'fail', reason, detail })
  return event.type === 'error' ? event.message : detail
}

export const lintUnparsedText = (reason: LintUnparsed): string => {
  const t = getT()
  switch (reason.kind) {
    case 'cut-off':
      return t.lintMain.cutOff
    case 'unreadable':
      return t.lintMain.unreadable
    case 'no-vault':
      return t.common.noVault
    case 'busy':
      return t.vaultMain.busyLint
    case 'cli':
      return vaultErrorText({ code: reason.code, detail: reason.detail })
    case 'engine':
      return engineFailText(reason.reason, reason.detail)
    case 'error':
      return reason.message
  }
}

export const toSemanticLintResult = (result: SemanticLintResult_Serialize): SemanticLintResult =>
  result.status === 'unparsed'
    ? { status: 'unparsed', reason: lintUnparsedText(result.reason) }
    : result

/**
 * AI 가 답은 했는데 그 답을 못 읽은 것 — 다시 점검하면 대개 풀린다. 그 밖(로그인·사용량·연결·보관함·바쁨)은
 * 점검을 마치지 못한 실패라 다시 돌려도 사용량만 쓴다. 그 문장은 화면의 오류 줄(toUserError)로 간다
 */
const UNREAD_ANSWER: ReadonlySet<LintUnparsed['kind']> = new Set(['cut-off', 'unreadable'])

/** Rust 명령이 거절한 꼴 — src-tauri error.rs 의 `{ code, detail }` */
const isCommandRejection = (e: unknown): boolean =>
  typeof e === 'object' &&
  e !== null &&
  !(e instanceof Error) &&
  typeof (e as { code?: unknown }).code === 'string'

type MergeOp = 'propose' | 'apply' | 'undo'

/** 합치기가 안 된 이유 → 화면 문장. 할 일 권유는 받기(합쳐 주세요)·되돌리기(되돌려 주세요)가 다르다 */
export const mergeFailureText = (f: MergeFailure, op: MergeOp): string => {
  const t = getT()
  const w = t.wikiMain
  const then = op === 'undo' ? t.mainErrors.thenUndo : t.mainErrors.thenMerge
  // 던져진 실패의 앞말 — 옛 판 핸들러가 붙이던 것
  const head = op === 'undo' ? w.undoFailed : op === 'apply' ? w.mergeFailed : w.proposeFailed
  switch (f.kind) {
    case 'no-vault':
      return t.common.noVault
    case 'only-wiki':
      return w.mergeOnlyWiki
    case 'page-gone':
      return w.pageGone(f.name)
    case 'same':
      return w.mergeSame
    case 'other-vault':
      return w.proposeBusy
    case 'busy':
      return t.vaultMain.busyLint
    case 'locked':
      return busyText(f.holder)
    case 'stopped':
      return w.proposeStopped
    case 'cli':
      return vaultErrorText({ code: f.code, detail: f.detail })
    case 'engine':
      return engineFailText(f.reason, f.detail)
    case 'error':
      return f.message
    case 'ai-unreadable':
      return w.aiUnreadable
    case 'ai-cut-off':
      return w.aiCutOff
    case 'ingest-busy':
      return t.mainErrors.ingestBusyThen(then)
    case 'no-history':
      return w.mergeNoHistory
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
    case 'stale':
      return w.mergeStale
    case 'untracked':
      return w.mergeUntracked
    case 'empty':
      return w.mergeEmpty
    case 'dirty':
      return w.mergeDirty
    case 'alias-failed':
      return `${head}${DETAIL_MARK}${t.wiki.mergeAliasFailed(
        f.why === 'not-map' ? t.wiki.frontmatterNotMapFix : t.wiki.frontmatterUnreadableFix
      )}`
    case 'undo-missing':
      return w.undoMissing
    case 'undo-changed':
      return w.undoChanged
    case 'undo-unsaved':
      return w.undoUnsaved
    case 'failed': {
      const unrestored =
        f.unrestored.length === 0 ? '' : `\n${w.unrestored}: ${f.unrestored.join(', ')}`
      return `${head}${DETAIL_MARK}${f.detail}${unrestored}`
    }
  }
}

export const lintApi = {
  lintAiPages: () => commands.lintAiPages(),
  lintAiRun: async () => {
    let result: SemanticLintResult_Serialize
    try {
      result = await commands.lintAiRun()
    } catch (e) {
      // Rust 명령 거절({ code, detail })만 사전 문장으로 — 그 밖의 오류는 그대로 넘겨 화면이 "점검을 마치지 못했어요"
      // + 접은 원문으로 그린다(vaultErrorText 는 모르는 오류를 저장 실패 문장으로 만든다)
      throw isCommandRejection(e) ? new Error(vaultErrorText(e)) : e
    }
    if (result.status === 'unparsed' && !UNREAD_ANSWER.has(result.reason.kind)) {
      throw new Error(lintUnparsedText(result.reason))
    }
    return toSemanticLintResult(result)
  },
  lintAiCancel: () => commands.lintAiCancel(),
  onLintAiEvent: (listener) =>
    subscribe<RustEngineEvent>(APP_EVENTS.lintAiEvent, (e) => listener(toEngineEvent(e))),
  mergePropose: async (relA, relB) => {
    try {
      const outcome = await commands.mergePropose(relA, relB)
      return outcome.status === 'proposed'
        ? outcome.proposal
        : { error: mergeFailureText(outcome.reason, 'propose') }
    } catch (e) {
      return { error: vaultErrorText(e) }
    }
  },
  mergeCancel: () => commands.mergeCancel(),
  mergeApply: async (input) => {
    const outcome = await commands.mergeApply(input)
    return outcome.status === 'merged'
      ? { ok: true, commit: outcome.commit, edited: outcome.edited }
      : { error: mergeFailureText(outcome.reason, 'apply') }
  },
  mergeUndo: async (commit) => {
    const outcome = await commands.mergeUndo(commit)
    return outcome.status === 'undone'
      ? { ok: true }
      : { error: mergeFailureText(outcome.reason, 'undo') }
  }
} satisfies Pick<
  AppApi,
  | 'lintAiPages'
  | 'lintAiRun'
  | 'lintAiCancel'
  | 'onLintAiEvent'
  | 'mergePropose'
  | 'mergeCancel'
  | 'mergeApply'
  | 'mergeUndo'
>
