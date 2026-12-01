// 팀 저장소 어댑터(플랜 s38) — 만들기·초대·조직/팀 보관함 목록·주소로 가져오기·목록에서 참여.
// Rust 는 실패를 종류(+인자)로 주고, 화면 문장은 여기서 사전(githubMain·syncMain·vaultMain)으로 만든다 —
// Electron 판 main 이 내던 문장과 같은 키다. GitHub 가 한 말(detail)과 설정 주소(link)는 따로 실어 "자세히" 에 남긴다.
import type {
  AppApi,
  CreateTeamRepoResult,
  GithubFailure,
  GithubOrgs,
  InviteResult,
  TeamVaults,
  VaultStatus
} from '../../../../shared/ipc-contract'
import {
  commands,
  type CloneFailure,
  type RepoFailure_Serialize as RepoFailure,
  type RepoWhy,
  type VaultStatus_Serialize
} from '../../../../shared/ipc/bindings'
import { getT } from '../i18n'
import { pushFailureText } from './sync'
import { toVaultStatus, vaultErrorText } from './vault'

/** GitHub 요청 실패의 종류 → 문장 */
const whyText = (why: RepoWhy): string => {
  const t = getT().githubMain
  switch (why.kind) {
    case 'login':
      return t.loginAbove
    case 'offline':
      return t.offline
    case 'signed-out':
      return t.signedOut
    case 'bad-repo-name':
      return t.badRepoName
    case 'no-org':
      return t.noOrg
    case 'no-repo-url':
      return t.noRepoUrl
    case 'repo-exists':
      return t.repoExists
    case 'org-blocks-app':
      return t.orgBlocksApp(why.org)
    case 'org-no-right':
      return t.orgNoRight(why.org)
    case 'create-failed':
      return t.createFailed(why.status)
    case 'bad-username':
      return t.badUsername
    case 'not-github-repo':
      return t.notGithubRepo
    case 'no-such-user':
      return t.noSuchUser(why.name)
    case 'user-check-failed':
      return t.userCheckFailed(why.status)
    case 'no-invite-right':
      return t.noInviteRight
    case 'invite-failed':
      return t.inviteFailed(why.status)
    case 'orgs-failed':
      return t.orgsFailed
    case 'relogin-orgs':
      return t.reloginOrgs
    case 'joinable-failed':
      return t.joinableFailed
    case 'vault-check-failed':
      return t.vaultCheckFailed
    case 'unknown-invite':
      return t.unknownInvite
    case 'accept-failed':
      return t.acceptFailed(why.status)
  }
}

/** 실패 → `{ ok: false, reason, detail?, link? }` — detail 은 GitHub 가 한 말 */
const failureOf = (failure: RepoFailure): GithubFailure => ({
  ok: false,
  reason: whyText(failure.why),
  ...(failure.detail == null ? {} : { detail: failure.detail }),
  ...(failure.link == null ? {} : { link: failure.link })
})

/** 받지 못한 이유 → 문장 */
export const cloneFailureText = (reason: CloneFailure): string => {
  const t = getT().syncMain
  switch (reason.kind) {
    case 'bad-url':
      return t.cloneBadUrl
    case 'exists':
      return t.cloneExists(reason.name)
    case 'timeout':
      return t.cloneTimeout
    case 'spawn':
      return `${t.cloneFailed} — ${reason.detail}`
    case 'login':
      return t.cloneLogin
    case 'auth':
      return getT().githubMain.signedOut
    case 'not-found':
      return t.cloneNotFound
    case 'offline':
      return t.cloneOffline
    case 'failed':
      return `${t.cloneFailed}${reason.detail}`
    case 'empty':
      return t.cloneEmpty
    case 'not-vault':
      // 읽기 중심 폴더로 열려도 무엇이 빠졌는지 이름으로 말한다
      return t.cloneNotVault(
        reason.missing.length > 0 ? t.cloneMissing(reason.missing.join('·')) : t.cloneReadOnly
      )
  }
}

/** 명령 자체가 거절되면(보관함 없음·앱 git 손상) 그 사유 문장 */
const rejected = (err: unknown): { ok: false; reason: string } => ({
  ok: false,
  reason: vaultErrorText(err)
})

const createTeamRepo = async (org: string | null, name: string): Promise<CreateTeamRepoResult> => {
  try {
    const out = await commands.createTeamRepo(org, name)
    if (out.status === 'created') return { ok: true, url: out.url }
    const { failure } = out
    if (failure.kind === 'read-only-folder') {
      return { ok: false, reason: getT().vaultMain.readOnlyFolder }
    }
    if (failure.kind === 'github') {
      return {
        ...failureOf(failure.failure),
        ...(failure.failure.why.kind === 'repo-exists' ? { exists: true as const } : {})
      }
    }
    // 저장소는 GitHub 에 생겼다 — 연결까지 됐으면 화면이 연결됨으로 넘어가 지금 올리기로 다시 올린다
    const t = getT().vaultMain
    const why =
      failure.reason.kind === 'push'
        ? pushFailureText(failure.reason.reason, 'connect')
        : t.linkProblem
    return {
      ok: false,
      reason: failure.connected ? t.createdNotPushed(why) : t.createdNotLinked(why, failure.url),
      ...(failure.reason.kind === 'problem' ? { detail: failure.reason.detail } : {}),
      ...(failure.connected ? { connected: true as const } : {})
    }
  } catch (err) {
    return rejected(err)
  }
}

const inviteMember = async (username: string): Promise<InviteResult> => {
  try {
    const out = await commands.inviteMember(username)
    if (out.status !== 'failed') return { ok: true, state: out.status }
    return out.failure.kind === 'link-first'
      ? { ok: false, reason: getT().vaultMain.linkFirst }
      : failureOf(out.failure.failure)
  } catch (err) {
    return rejected(err)
  }
}

const githubOrgs = async (): Promise<GithubOrgs> => {
  try {
    const out = await commands.githubOrgs()
    if (out.status === 'listed') return { ok: true, orgs: out.orgs }
    return {
      ...failureOf(out.failure),
      ...(out.failure.why.kind === 'relogin-orgs' ? { relogin: true as const } : {})
    }
  } catch (err) {
    return rejected(err)
  }
}

const githubTeamVaults = async (): Promise<TeamVaults> => {
  try {
    const out = await commands.githubTeamVaults()
    return out.status === 'listed'
      ? { ok: true, vaults: out.vaults, invitations: out.invitations }
      : failureOf(out.failure)
  } catch (err) {
    return rejected(err)
  }
}

/** 받기 실패의 사유를 문장으로 — 열려 있던 보관함은 그대로 남는다 */
const importedStatus = (s: VaultStatus_Serialize): VaultStatus => {
  const status = toVaultStatus(s)
  const error = s.error
  if (error?.code === 'not-repo-url') status.error = getT().vaultMain.notRepoUrl
  else if (error?.code === 'need-login') status.error = getT().githubMain.loginAbove
  else if (error?.code === 'invite') status.error = whyText(error.failure.why)
  else if (error?.code === 'clone') status.error = cloneFailureText(error.reason)
  return status
}

/** 거절된 명령 — 상태를 다시 읽어 사유를 붙인다(Electron 판도 상태 + error 로 답했다) */
const importing = async (run: () => Promise<VaultStatus_Serialize>): Promise<VaultStatus> => {
  try {
    return importedStatus(await run())
  } catch (err) {
    return { ...toVaultStatus(await commands.vaultGetStatus()), error: vaultErrorText(err) }
  }
}

export const teamRepoApi = {
  createTeamRepo,
  inviteMember,
  githubOrgs,
  githubTeamVaults,
  importVault: (url) => importing(() => commands.vaultImport(url)),
  joinTeamVault: (url: string, invitationId?: number) =>
    importing(() => commands.vaultJoinTeam(url, invitationId ?? null))
} satisfies Pick<
  AppApi,
  | 'createTeamRepo'
  | 'inviteMember'
  | 'githubOrgs'
  | 'githubTeamVaults'
  | 'importVault'
  | 'joinTeamVault'
>
