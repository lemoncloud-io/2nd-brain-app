// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { messages } from '../../../../shared/i18n'
import { prReviewApi } from './pr-review'

const ko = messages('ko')

describe('Tauri PR 리뷰 어댑터', () => {
  let replies: Record<string, (args: Record<string, unknown>) => unknown>

  beforeEach(() => {
    replies = {}
    mockIPC((cmd, args) => {
      const reply = replies[cmd]
      if (!reply) throw new Error('unexpected ' + cmd)
      return reply((args ?? {}) as Record<string, unknown>)
    })
  })

  afterEach(() => clearMocks())

  it('준비된 답은 그대로, 거절은 사전 문장과 로그인 여부로', async () => {
    replies['pr_review_list'] = () => ({ kind: 'ready', repo: 'team/vault', pulls: [] })
    expect(await prReviewApi.listPullRequests()).toEqual({
      ok: true,
      repo: 'team/vault',
      pulls: []
    })
    replies['pr_review_list'] = () => ({
      kind: 'refused',
      reason: { kind: 'github', failure: { kind: 'need-login' } }
    })
    expect(await prReviewApi.listPullRequests()).toEqual({
      ok: false,
      reason: ko.githubMain.needLogin,
      needLogin: true
    })
    replies['pr_review_files'] = (args) => {
      expect(args).toEqual({ number: 7 })
      return { kind: 'refused', reason: { kind: 'not-linked' } }
    }
    expect(await prReviewApi.pullRequestFiles(7)).toEqual({
      ok: false,
      reason: ko.prReview.notLinked,
      needLogin: false
    })
  })
})
