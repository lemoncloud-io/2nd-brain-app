// PR 리뷰 보기 어댑터(플랜 s23) — 읽기는 Rust doki-github review.rs. 거절 까닭을 사전 문장으로 바꾼다
import type { AppApi, PrRefused } from '../../../../shared/ipc-contract'
import { commands, type PrRefusal_Serialize as PrRefusal } from '../../../../shared/ipc/bindings'
import { getT } from '../i18n'
import { githubFailureText } from './sync'

export const prRefusalText = (reason: PrRefusal): PrRefused => {
  const t = getT()
  switch (reason.kind) {
    case 'no-vault':
      return { ok: false, reason: t.common.noVault, needLogin: false }
    case 'not-linked':
      return { ok: false, reason: t.prReview.notLinked, needLogin: false }
    case 'bad-number':
      return { ok: false, reason: t.prReview.badNumber, needLogin: false }
    case 'github':
      return {
        ok: false,
        reason: githubFailureText(reason.failure),
        needLogin: reason.failure.kind === 'need-login'
      }
  }
}

export const prReviewApi = {
  listPullRequests: async () => {
    const reply = await commands.prReviewList()
    return reply.kind === 'ready'
      ? { ok: true as const, repo: reply.repo, pulls: reply.pulls }
      : prRefusalText(reply.reason)
  },
  pullRequestFiles: async (number: number) => {
    const reply = await commands.prReviewFiles(number)
    return reply.kind === 'ready'
      ? { ok: true as const, files: reply.pull }
      : prRefusalText(reply.reason)
  }
} satisfies Pick<AppApi, 'listPullRequests' | 'pullRequestFiles'>
