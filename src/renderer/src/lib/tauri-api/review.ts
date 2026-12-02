// 승인 도메인 어댑터 — 승인 목록·확정·직후 되돌리기·검토 항목(플랜 s14).
// Rust 는 실패를 종류로 주고, 화면 문장은 여기서 사전으로 만든다(Electron 판 main 이 내던 문장과 같은 키).
// 확정 뒤 GitHub 쪽 결과(확인 요청·올린 주소)는 그대로, 보내지 못한 이유는 문장으로 바꾼다
import type {
  AppApi,
  FinalizeOutcome,
  ReviewItem,
  ReviewListing,
  UndoMergeOutcome
} from '../../../../shared/ipc-contract'
import {
  commands,
  type ReviewFailure,
  type ReviewItem_Serialize
} from '../../../../shared/ipc/bindings'
import { getT } from '../i18n'
import { busyText } from './ingest'
import { githubFailureText, pushFailureText, shareFailureText } from './sync'
import { vaultErrorText } from './vault'

/** 승인·되돌리기가 안 된 이유 → 화면 문장 */
export const reviewFailureText = (f: ReviewFailure): string => {
  const t = getT()
  const review = t.reviewMain
  switch (f.kind) {
    case 'no-vault':
      return t.common.noVault
    case 'read-only-folder':
      return t.vaultMain.readOnlyFolder
    case 'git-missing':
      return vaultErrorText({ code: 'git-missing', detail: '' })
    case 'busy':
      return busyText(f.holder)
    case 'no-default-branch':
      return t.mainErrors.noDefaultBranch
    case 'idle':
      return review.nothingToApprove
    case 'raw-changed':
      return review.rawChanged(f.changes.join(', '))
    case 'unknown-reject':
      return review.unknownReject(f.paths.join(', '))
    case 'edited-reject':
      return review.editedReject(f.pages.join(', '))
    case 'verify-unavailable':
      return t.engineMain.notVaultFolder(f.expected.join(', '))
    // 무엇이 안 됐는지(넣기·되돌리기)는 화면이 앞에 붙인다
    case 'git':
      return review.gitFailure(f.detail)
    case 'not-draft':
      return review.notDraft
    case 'no-draft-to-undo':
      return review.noDraftToUndo
    case 'undo-moved':
      return review.undoMoved
    case 'unsaved-vault':
      return review.unsavedVault
    case 'undo-pushed':
      return review.undoPushed
  }
}

const toReviewItem = (item: ReviewItem_Serialize): ReviewItem => ({
  ...item,
  createdAt: item.createdAt ?? 0
})

export const reviewApi = {
  listReview: async (): Promise<ReviewListing | { error: string; idle?: true }> => {
    const outcome = await commands.reviewList()
    if (outcome.status === 'ready') return outcome.listing
    const error = reviewFailureText(outcome.reason)
    return outcome.reason.kind === 'idle' ? { error, idle: true } : { error }
  },
  finalizeReview: async (rejectedPaths: string[]): Promise<FinalizeOutcome> => {
    const outcome = await commands.reviewFinalize(rejectedPaths)
    if (outcome.status === 'merged') {
      return {
        status: 'merged',
        branch: outcome.branch,
        rejected: outcome.rejected,
        teamReview: outcome.teamReview,
        shareError: outcome.shareError === null ? null : shareFailureText(outcome.shareError),
        published: outcome.published,
        publishError: outcome.publishError === null ? null : pushFailureText(outcome.publishError)
      }
    }
    if (outcome.status === 'verify-failed') return outcome
    return { status: 'failed', reason: reviewFailureText(outcome.reason) }
  },
  undoMerge: async (branch: string): Promise<UndoMergeOutcome> => {
    const outcome = await commands.reviewUndoMerge(branch)
    switch (outcome.status) {
      case 'undone':
        return outcome
      case 'failed':
        return { status: 'failed', reason: reviewFailureText(outcome.reason) }
      case 'close-failed':
        return { status: 'failed', reason: githubFailureText(outcome.reason) }
    }
  },
  listReviewItems: async (): Promise<ReviewItem[]> =>
    (await commands.reviewItemsList()).map(toReviewItem),
  dismissReviewItem: (id: string): Promise<boolean> => commands.reviewItemsDismiss(id),
  listDismissedReviewItems: async (): Promise<ReviewItem[]> =>
    (await commands.reviewItemsListDismissed()).map(toReviewItem),
  restoreReviewItem: (id: string): Promise<boolean> => commands.reviewItemsRestore(id)
} satisfies Partial<AppApi>
