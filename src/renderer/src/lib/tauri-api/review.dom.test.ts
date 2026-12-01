// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { messages } from '../../../../shared/i18n'
import { createTauriApi } from './index'
import { reviewFailureText } from './review'

const ko = messages('ko')
type Reply = (args: Record<string, unknown>) => unknown

const BRANCH = 'app/ingest-2026-11-30'

describe('Tauri 승인 어댑터', () => {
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

  it('목록 — 준비된 목록은 그대로, 작업 브랜치가 아니면 idle 빈 상태, 나머지는 오류 문장', async () => {
    const listing = {
      branch: BRANCH,
      defaultBranch: 'main',
      pages: [{ path: 'wiki/a.md', slug: 'a', status: 'added' }],
      others: [{ path: 'raw/a.md', status: 'A' }]
    }
    replies['review_list'] = () => ({ status: 'ready', listing })
    const api = createTauriApi()
    expect(await api.listReview()).toEqual(listing)

    replies['review_list'] = () => ({ status: 'failed', reason: { kind: 'idle' } })
    expect(await api.listReview()).toEqual({
      error: ko.reviewMain.nothingToApprove,
      idle: true
    })
    replies['review_list'] = () => ({ status: 'failed', reason: { kind: 'no-vault' } })
    expect(await api.listReview()).toEqual({ error: ko.common.noVault })
  })

  it('확정 — 거절 경로를 넘기고, 팀 저장소가 없으면 팀 칸이 비고, 검증 실패는 결함 그대로', async () => {
    const seen: unknown[] = []
    replies['review_finalize'] = (args) => {
      seen.push(args.rejected)
      return {
        status: 'merged',
        branch: BRANCH,
        rejected: ['a'],
        teamReview: null,
        shareError: null,
        published: null,
        publishError: null
      }
    }
    const api = createTauriApi()
    expect(await api.finalizeReview(['wiki/a.md'])).toEqual({
      status: 'merged',
      branch: BRANCH,
      rejected: ['a'],
      teamReview: null,
      shareError: null,
      published: null,
      publishError: null
    })
    expect(seen).toEqual([['wiki/a.md']])

    replies['review_finalize'] = () => ({ status: 'verify-failed', defects: ['wiki/a.md:1 x'] })
    expect(await api.finalizeReview([])).toEqual({
      status: 'verify-failed',
      defects: ['wiki/a.md:1 x']
    })
    replies['review_finalize'] = () => ({
      status: 'failed',
      reason: { kind: 'busy', holder: 'ingest' }
    })
    expect(await api.finalizeReview([])).toEqual({
      status: 'failed',
      reason: ko.vaultMain.busyIngest
    })
  })

  it('확정 뒤 GitHub — 확인 요청·올린 주소는 그대로, 보내지 못한 이유는 사전 문장', async () => {
    const merged = { status: 'merged', branch: BRANCH, rejected: [] }
    const api = createTauriApi()
    const review = { number: 7, url: 'https://github.com/mina/vault/pull/7' }
    replies['review_finalize'] = () => ({
      ...merged,
      teamReview: review,
      shareError: null,
      published: null,
      publishError: null
    })
    expect(await api.finalizeReview([])).toMatchObject({ teamReview: review, shareError: null })
    replies['review_finalize'] = () => ({
      ...merged,
      teamReview: null,
      shareError: { kind: 'public-repo' },
      published: 'https://github.com/mina/vault',
      publishError: { kind: 'public-repo' }
    })
    expect(await api.finalizeReview([])).toMatchObject({
      teamReview: null,
      shareError: ko.syncMain.publicRepo,
      published: 'https://github.com/mina/vault',
      publishError: ko.syncMain.publicRepo
    })
  })

  it('되돌리기 — 팀 확인 요청을 닫지 못하면 GitHub 실패 문장', async () => {
    replies['review_undo_merge'] = () => ({
      status: 'close-failed',
      reason: { kind: 'no-push-right', status: 403 }
    })
    const api = createTauriApi()
    expect(await api.undoMerge(BRANCH)).toEqual({
      status: 'failed',
      reason: ko.githubMain.noPushRight(403)
    })
  })

  it('되돌리기 — 성공은 그대로, 거절은 사전 문장', async () => {
    const seen: unknown[] = []
    replies['review_undo_merge'] = (args) => {
      seen.push(args.branch)
      return { status: 'undone', branch: BRANCH }
    }
    const api = createTauriApi()
    expect(await api.undoMerge(BRANCH)).toEqual({ status: 'undone', branch: BRANCH })
    expect(seen).toEqual([BRANCH])
    replies['review_undo_merge'] = () => ({ status: 'failed', reason: { kind: 'undo-pushed' } })
    expect(await api.undoMerge(BRANCH)).toEqual({
      status: 'failed',
      reason: ko.reviewMain.undoPushed
    })
  })

  it('검토 항목 — 목록·무시·되살리기를 그대로 잇는다', async () => {
    const item = {
      id: 'abc',
      source: 'verify',
      kind: 'defect',
      title: 'wiki/a.md:1 x',
      detail: '',
      rel: 'wiki/a.md',
      createdAt: 5,
      dismissed: false
    }
    replies['review_items_list'] = () => [item]
    replies['review_items_list_dismissed'] = () => [{ ...item, dismissed: true }]
    replies['review_items_dismiss'] = (args) => args.id === 'abc'
    replies['review_items_restore'] = () => false
    const api = createTauriApi()
    expect(await api.listReviewItems()).toEqual([item])
    expect((await api.listDismissedReviewItems())[0].dismissed).toBe(true)
    expect(await api.dismissReviewItem('abc')).toBe(true)
    expect(await api.restoreReviewItem('abc')).toBe(false)
  })

  it('실패 종류 → 옛 판 main 이 내던 문장', () => {
    const r = ko.reviewMain
    expect(reviewFailureText({ kind: 'read-only-folder' })).toBe(ko.vaultMain.readOnlyFolder)
    expect(reviewFailureText({ kind: 'git-missing' })).toBe(ko.mainErrors.appDamaged)
    expect(reviewFailureText({ kind: 'busy', holder: 'finalize' })).toBe(ko.vaultMain.busyFinalize)
    expect(reviewFailureText({ kind: 'no-default-branch' })).toBe(ko.mainErrors.noDefaultBranch)
    expect(reviewFailureText({ kind: 'raw-changed', changes: ['M raw/a.md', 'D raw/b.md'] })).toBe(
      r.rawChanged('M raw/a.md, D raw/b.md')
    )
    expect(reviewFailureText({ kind: 'unknown-reject', paths: ['raw/a.md'] })).toBe(
      r.unknownReject('raw/a.md')
    )
    expect(reviewFailureText({ kind: 'verify-unavailable', expected: ['wiki', 'raw'] })).toBe(
      ko.engineMain.notVaultFolder('wiki, raw')
    )
    expect(reviewFailureText({ kind: 'git', step: 'apply', detail: 'boom' })).toBe(
      r.gitFailure(r.applyFailed, 'boom')
    )
    expect(reviewFailureText({ kind: 'git', step: 'unapply', detail: 'boom' })).toBe(
      r.gitFailure(r.unapplyFailed, 'boom')
    )
    expect(reviewFailureText({ kind: 'not-draft' })).toBe(r.notDraft)
    expect(reviewFailureText({ kind: 'no-draft-to-undo' })).toBe(r.noDraftToUndo)
    expect(reviewFailureText({ kind: 'undo-moved' })).toBe(r.undoMoved)
    expect(reviewFailureText({ kind: 'unsaved-vault' })).toBe(r.unsavedVault)
  })
})
