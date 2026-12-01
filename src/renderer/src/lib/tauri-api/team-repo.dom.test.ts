// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { messages } from '../../../../shared/i18n'
import { teamRepoApi } from './team-repo'

const ko = messages('ko')
type Reply = (args: Record<string, unknown>) => unknown

const github = (
  why: Record<string, unknown>,
  extra: Record<string, unknown> = {}
): Record<string, unknown> => ({
  kind: 'github',
  failure: { why, ...extra }
})

const status = (error: unknown): Record<string, unknown> => ({
  vaultDir: '/v',
  valid: true,
  missing: [],
  kind: 'full',
  recentVaults: ['/v'],
  error,
  adopted: null,
  starter: null
})

describe('Tauri 팀 저장소 어댑터', () => {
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

  it('만들기 — 성공은 주소, 저장소가 안 생긴 실패는 사전 문장·원문·설정 주소·exists', async () => {
    replies['create_team_repo'] = (args) => {
      expect(args).toEqual({ org: 'acme', name: 'team' })
      return { status: 'created', url: 'https://github.com/acme/team.git' }
    }
    expect(await teamRepoApi.createTeamRepo('acme', 'team')).toEqual({
      ok: true,
      url: 'https://github.com/acme/team.git'
    })
    replies['create_team_repo'] = () => ({
      status: 'failed',
      failure: github(
        { kind: 'org-blocks-app', org: 'acme' },
        { detail: 'OAuth App access restrictions', link: 'https://github.com/organizations/acme/x' }
      )
    })
    expect(await teamRepoApi.createTeamRepo('acme', 'team')).toEqual({
      ok: false,
      reason: ko.githubMain.orgBlocksApp('acme'),
      detail: 'OAuth App access restrictions',
      link: 'https://github.com/organizations/acme/x'
    })
    replies['create_team_repo'] = () => ({
      status: 'failed',
      failure: github({ kind: 'repo-exists' }, { detail: 'name already exists' })
    })
    expect(await teamRepoApi.createTeamRepo(null, 'x')).toEqual({
      ok: false,
      reason: ko.githubMain.repoExists,
      detail: 'name already exists',
      exists: true
    })
    replies['create_team_repo'] = () => ({
      status: 'failed',
      failure: { kind: 'read-only-folder' }
    })
    expect(await teamRepoApi.createTeamRepo(null, 'x')).toEqual({
      ok: false,
      reason: ko.vaultMain.readOnlyFolder
    })
  })

  it('만들기 — 저장소는 생겼는데 잇지 못했으면 연결 여부로 다르게 말한다', async () => {
    const url = 'https://github.com/alice/2nd-brain.git'
    replies['create_team_repo'] = () => ({
      status: 'failed',
      failure: {
        kind: 'link',
        reason: { kind: 'push', reason: { kind: 'login' } },
        url,
        connected: false
      }
    })
    const login = ko.githubMain.loginAbove
    expect(await teamRepoApi.createTeamRepo(null, '2nd-brain')).toEqual({
      ok: false,
      reason: ko.vaultMain.createdNotLinked(login, url)
    })
    replies['create_team_repo'] = () => ({
      status: 'failed',
      failure: {
        kind: 'link',
        reason: { kind: 'problem', detail: 'boom' },
        url,
        connected: true
      }
    })
    expect(await teamRepoApi.createTeamRepo(null, '2nd-brain')).toEqual({
      ok: false,
      reason: ko.vaultMain.createdNotPushed(ko.vaultMain.linkProblem),
      detail: 'boom',
      connected: true
    })
  })

  it('초대 — 초대함·이미 있음·먼저 연결·GitHub 실패', async () => {
    replies['invite_member'] = () => ({ status: 'invited' })
    expect(await teamRepoApi.inviteMember('bob')).toEqual({ ok: true, state: 'invited' })
    replies['invite_member'] = () => ({ status: 'already' })
    expect(await teamRepoApi.inviteMember('bob')).toEqual({ ok: true, state: 'already' })
    replies['invite_member'] = () => ({ status: 'failed', failure: { kind: 'link-first' } })
    expect(await teamRepoApi.inviteMember('bob')).toEqual({
      ok: false,
      reason: ko.vaultMain.linkFirst
    })
    replies['invite_member'] = () => ({
      status: 'failed',
      failure: github({ kind: 'no-such-user', name: 'bob' })
    })
    expect(await teamRepoApi.inviteMember('bob')).toEqual({
      ok: false,
      reason: ko.githubMain.noSuchUser('bob')
    })
  })

  it('조직·팀 보관함 목록 — 예전 로그인은 relogin, 목록은 그대로', async () => {
    replies['github_orgs'] = () => ({ status: 'listed', orgs: ['acme'] })
    expect(await teamRepoApi.githubOrgs()).toEqual({ ok: true, orgs: ['acme'] })
    replies['github_orgs'] = () => ({
      status: 'failed',
      failure: { why: { kind: 'relogin-orgs' } }
    })
    expect(await teamRepoApi.githubOrgs()).toEqual({
      ok: false,
      reason: ko.githubMain.reloginOrgs,
      relogin: true
    })
    const found = {
      vaults: [{ fullName: 'acme/team', url: 'https://github.com/acme/team.git' }],
      invitations: [
        { id: 42, fullName: 'lab/notes', url: 'https://github.com/lab/notes.git', inviter: 'carol' }
      ]
    }
    replies['github_team_vaults'] = () => ({ status: 'listed', ...found })
    expect(await teamRepoApi.githubTeamVaults()).toEqual({ ok: true, ...found })
    replies['github_team_vaults'] = () => ({
      status: 'failed',
      failure: { why: { kind: 'vault-check-failed' } }
    })
    expect(await teamRepoApi.githubTeamVaults()).toEqual({
      ok: false,
      reason: ko.githubMain.vaultCheckFailed
    })
  })

  it('가져오기·참여 — 받지 못한 이유는 상태의 error 문장, 초대 번호는 그대로 보낸다', async () => {
    replies['vault_import'] = (args) => {
      expect(args).toEqual({ url: 'github.com/acme/team' })
      return status({ code: 'not-repo-url' })
    }
    expect(await teamRepoApi.importVault('github.com/acme/team')).toMatchObject({
      vaultDir: '/v',
      error: ko.vaultMain.notRepoUrl
    })
    replies['vault_import'] = () => status({ code: 'need-login' })
    expect((await teamRepoApi.importVault('x')).error).toBe(ko.githubMain.loginAbove)

    replies['vault_join_team'] = (args) => {
      expect(args).toEqual({ url: 'https://github.com/acme/team.git', invitationId: 42 })
      return status({ code: 'invite', failure: { why: { kind: 'accept-failed', status: 500 } } })
    }
    expect((await teamRepoApi.joinTeamVault('https://github.com/acme/team.git', 42)).error).toBe(
      ko.githubMain.acceptFailed(500)
    )

    replies['vault_join_team'] = (args) => {
      expect(args).toEqual({ url: 'x', invitationId: null })
      return status({ code: 'clone', reason: { kind: 'not-vault', missing: ['wiki'] } })
    }
    expect((await teamRepoApi.joinTeamVault('x')).error).toBe(
      ko.syncMain.cloneNotVault(ko.syncMain.cloneMissing('wiki'))
    )
    replies['vault_join_team'] = () =>
      status({ code: 'clone', reason: { kind: 'exists', name: 't' } })
    expect((await teamRepoApi.joinTeamVault('x')).error).toBe(ko.syncMain.cloneExists('t'))
    replies['vault_import'] = () => status(null)
    expect((await teamRepoApi.importVault('x')).error).toBeUndefined()
  })

  it('명령이 거절되면(보관함 없음) 그 사유 문장', async () => {
    replies['create_team_repo'] = () => {
      throw { code: 'no-vault', detail: '' }
    }
    expect(await teamRepoApi.createTeamRepo(null, 'x')).toEqual({
      ok: false,
      reason: ko.common.noVault
    })
  })
})
