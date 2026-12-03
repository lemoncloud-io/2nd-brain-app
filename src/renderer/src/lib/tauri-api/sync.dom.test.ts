// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { messages } from '../../../../shared/i18n'
import type { AuthFailure, SyncState_Serialize } from '../../../../shared/ipc/bindings'
import { authFailureText, IDLE_SYNC, syncApi } from './sync'

const ko = messages('ko')

const rustState = (over: Partial<SyncState_Serialize> = {}): SyncState_Serialize => ({
  ...IDLE_SYNC,
  error: null,
  ...over
})

describe('Tauri 팀 저장소 어댑터', () => {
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

  it('로그인 — 코드와 주소를 주고, 실패는 사전 문장', async () => {
    replies['github_auth_start'] = () => ({
      status: 'started',
      userCode: 'WDJB-MJHT',
      verificationUri: 'https://github.com/login/device'
    })
    expect(await syncApi.githubAuthStart()).toEqual({
      ok: true,
      userCode: 'WDJB-MJHT',
      verificationUri: 'https://github.com/login/device'
    })
    replies['github_auth_finish'] = () => ({ status: 'failed', reason: { kind: 'denied' } })
    expect(await syncApi.githubAuthFinish()).toEqual({ ok: false, reason: ko.githubMain.denied })
    replies['github_auth_finish'] = () => ({ status: 'signed-in', login: 'mina' })
    expect(await syncApi.githubAuthFinish()).toEqual({ ok: true })
    replies['github_auth_state'] = () => ({ loggedIn: true, login: null })
    expect(await syncApi.githubAuthState()).toEqual({ loggedIn: true })
  })

  it('받기 상태의 실패는 문장, 명령이 거절되면 빈 상태에 사유', async () => {
    replies['sync_vault'] = () =>
      rustState({ error: { kind: 'fetch-failed', detail: ' — boom' }, skipped: 'busy' })
    const state = await syncApi.syncVault()
    expect(state.error).toBe(`${ko.syncMain.fetchFailed} — boom`)
    expect(state.skipped).toBe('busy')
    replies['sync_vault'] = () => {
      throw { code: 'no-vault', detail: '' }
    }
    expect(await syncApi.syncVault()).toEqual({ ...IDLE_SYNC, error: ko.common.noVault })
  })

  it('보내기 — 공개 저장소·막힌 커밋·올리기 실패를 각자의 문장으로', async () => {
    const answer: { value: unknown } = { value: null }
    replies['share_edits'] = (args) => {
      expect(args).toEqual({ include: ['wiki/new.md'] })
      return answer.value
    }
    answer.value = { status: 'sent', url: 'https://github.com/team/vault/pull/3', added: true }
    expect(await syncApi.shareEdits(['wiki/new.md'])).toEqual({
      ok: true,
      url: 'https://github.com/team/vault/pull/3',
      added: true
    })
    answer.value = {
      status: 'failed',
      reason: { kind: 'share', reason: { kind: 'public-repo' } }
    }
    expect(await syncApi.shareEdits(['wiki/new.md'])).toEqual({
      ok: false,
      reason: ko.syncMain.publicRepo
    })
    answer.value = { status: 'failed', reason: { kind: 'blocked', blocked: 'conflict-pending' } }
    expect(await syncApi.shareEdits(['wiki/new.md'])).toEqual({
      ok: false,
      reason: ko.syncMain.conflictPending(ko.mainErrors.thenSend)
    })
    answer.value = {
      status: 'failed',
      reason: {
        kind: 'share',
        reason: { kind: 'push', reason: { kind: 'timeout', minutes: 10 } }
      }
    }
    expect(await syncApi.shareEdits(['wiki/new.md'])).toEqual({
      ok: false,
      reason: ko.syncMain.pushTimeout(10)
    })
    answer.value = {
      status: 'failed',
      reason: {
        kind: 'share',
        reason: { kind: 'github', reason: { kind: 'send-failed', status: 500, message: 'oops' } }
      }
    }
    expect(await syncApi.shareEdits(['wiki/new.md'])).toEqual({
      ok: false,
      reason: `${ko.githubMain.sendFailed(500)} — oops`
    })
  })

  it('연결·올리기 — 로그인 문장은 어디서 불렀는지 따른다', async () => {
    replies['connect_remote'] = () => ({ status: 'failed', reason: { kind: 'login' } })
    expect(await syncApi.connectRemote('https://github.com/team/vault')).toEqual({
      ok: false,
      reason: ko.githubMain.loginAbove
    })
    replies['push_remote'] = () => ({ status: 'failed', reason: { kind: 'login' } })
    expect(await syncApi.pushRemote()).toEqual({ ok: false, reason: ko.syncMain.pushLogin })
    replies['push_remote'] = () => ({
      status: 'failed',
      reason: { kind: 'sync', reason: { kind: 'fetch-offline' } }
    })
    expect(await syncApi.pushRemote()).toEqual({ ok: false, reason: ko.syncMain.fetchOffline })
    replies['push_remote'] = () => ({ status: 'pushed' })
    expect(await syncApi.pushRemote()).toEqual({ ok: true })
    replies['get_remote'] = () => ({
      url: 'https://github.com/team/vault.git',
      webUrl: 'https://github.com/team/vault',
      public: true
    })
    expect(await syncApi.getRemote()).toEqual({
      url: 'https://github.com/team/vault.git',
      webUrl: 'https://github.com/team/vault',
      public: true
    })
    replies['disconnect_remote'] = () => null
    expect(await syncApi.disconnectRemote()).toBeNull()
  })

  it('충돌 고르기 — 두 내용·남은 목록, 고를 수 없으면 문장', async () => {
    replies['read_conflict'] = () => ({
      status: 'sides',
      sides: { path: 'wiki/a.md', team: 'T', mine: null }
    })
    expect(await syncApi.readConflict('wiki/a.md')).toEqual({
      path: 'wiki/a.md',
      team: 'T',
      mine: null
    })
    replies['read_conflict'] = () => ({ status: 'failed', reason: 'pick-unavailable' })
    expect(await syncApi.readConflict('wiki/a.md')).toEqual({ error: ko.syncMain.pickUnavailable })
    replies['resolve_conflict'] = (args) => {
      expect(args).toEqual({ path: 'wiki/a.md', pick: 'mine' })
      return { status: 'done', remaining: ['wiki/b.md'] }
    }
    expect(await syncApi.resolveConflict('wiki/a.md', 'mine')).toEqual({
      ok: true,
      remaining: ['wiki/b.md']
    })
  })

  it.each<[AuthFailure, string]>([
    [{ kind: 'expired' }, ko.githubMain.expired],
    [{ kind: 'org-blocked' }, ko.githubMain.orgBlockedLogin],
    [{ kind: 'slow-down' }, ko.githubMain.slowDown],
    [{ kind: 'unfinished', code: 'x' }, ko.githubMain.loginUnfinished('x')],
    [{ kind: 'no-code' }, ko.githubMain.noCode],
    [{ kind: 'unreachable' }, ko.githubMain.unreachable],
    [{ kind: 'start-first' }, ko.githubMain.startFirst]
  ])('%o → 문장', (reason, text) => {
    expect(authFailureText(reason)).toBe(text)
  })
})
