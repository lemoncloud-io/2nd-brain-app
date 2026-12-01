// GitHub 로그인·팀 변경 받기·내 수정 보내기·팀 저장소 연결 어댑터(플랜 s19).
// Rust 는 실패를 종류로 주고, 화면 문장은 여기서 사전(githubMain·syncMain·vaultMain·reviewMain)으로 만든다 —
// Electron 판 main 이 내던 문장과 같은 키다. 토큰은 화면에 오지 않는다.
import type {
  AppApi,
  ConflictSides,
  GithubAuthStart,
  PushResult,
  RemoteStatus,
  ShareEditsResult,
  SyncState
} from '../../../../shared/ipc-contract'
import {
  commands,
  type AuthFailure,
  type CommitBlocked,
  type ConflictFailure,
  type GithubFailure_Serialize as GithubFailure,
  type PushFailure,
  type RemoteStatus_Serialize as RustRemoteStatus,
  type ShareFailure_Serialize as ShareFailure,
  type ShareRefusal_Serialize as ShareRefusal,
  type SyncFailure,
  type SyncState_Serialize as RustSyncState
} from '../../../../shared/ipc/bindings'
import { getT } from '../i18n'
import { subscribe } from './core'
import { vaultErrorText } from './vault'

/** 로그인하지 못한 이유 → 문장 */
export const authFailureText = (reason: AuthFailure): string => {
  const t = getT().githubMain
  switch (reason.kind) {
    case 'denied':
      return t.denied
    case 'expired':
      return t.expired
    case 'org-blocked':
      return t.orgBlockedLogin
    case 'slow-down':
      return t.slowDown
    case 'unfinished':
      return t.loginUnfinished(reason.code)
    case 'no-code':
      return t.noCode
    case 'unreachable':
      return t.unreachable
    case 'start-first':
      return t.startFirst
  }
}

/** 받지 못한 이유 → 문장 */
export const syncFailureText = (reason: SyncFailure): string => {
  const t = getT().syncMain
  switch (reason.kind) {
    case 'fetch-login':
      return t.fetchLogin
    case 'login-expired':
      return t.loginExpired
    case 'fetch-not-found':
      return t.fetchNotFound
    case 'fetch-offline':
      return t.fetchOffline
    case 'fetch-timeout':
      return t.fetchTimeout
    case 'fetch-failed':
      return `${t.fetchFailed}${reason.detail}`
    case 'merge-failed':
      return t.mergeFailed
    case 'switch-failed':
      return t.switchFailed
    case 'failed':
      return t.pullFailed
  }
}

/** 올리지 못한 이유 → 문장. connect = 연결하며 첫 올리기(로그인 문장이 "위의 로그인" 이다) */
export const pushFailureText = (reason: PushFailure, via: 'push' | 'connect' = 'push'): string => {
  const t = getT()
  const s = t.syncMain
  switch (reason.kind) {
    case 'not-linked':
      return via === 'push' ? s.githubNotLinked : s.notLinked
    case 'read-only-folder':
      return t.vaultMain.readOnlyFolder
    case 'no-default-branch':
      return t.mainErrors.noDefaultBranch
    case 'public-repo':
      return s.publicRepo
    case 'repo-not-empty':
      return t.vaultMain.repoNotEmpty
    case 'not-repo-url':
      return t.vaultMain.notRepoUrl
    case 'not-found':
      return s.pushNotFound
    case 'login':
      return via === 'connect' ? t.githubMain.loginAbove : s.pushLogin
    case 'auth':
      return s.loginExpired
    case 'behind':
      return s.pushBehind
    case 'offline':
      return s.pushOffline
    case 'timeout':
      return s.pushTimeout(reason.minutes)
    case 'failed':
      return `${s.pushFailed}${reason.detail}`
    case 'conflict':
      return s.pushConflict
    case 'stuck':
      return s.pushStuck
    case 'sync':
      return syncFailureText(reason.reason)
  }
}

/** GitHub REST 실패 → 문장 */
export const githubFailureText = (reason: GithubFailure): string => {
  const t = getT().githubMain
  switch (reason.kind) {
    case 'need-login':
      return t.needLogin
    case 'offline':
      return t.offline
    case 'already-sent':
      return t.alreadySent
    case 'org-blocked':
      return t.orgBlocked
    case 'no-push-right':
      return t.noPushRight(reason.status)
    case 'no-read-right':
      return t.noReadRight(reason.status)
    case 'repo-not-found':
      return t.repoNotFound
    case 'send-failed':
      return `${t.sendFailed(reason.status)}${reason.message ? ` — ${reason.message}` : ''}`
    case 'not-github-repo':
      return t.notGithubRepo
    case 'no-result':
      return t.noResult
  }
}

export const shareFailureText = (reason: ShareFailure): string => {
  const t = getT()
  switch (reason.kind) {
    case 'not-linked':
      return t.syncMain.notLinked
    case 'public-repo':
      return t.syncMain.publicRepo
    case 'no-default-branch':
      return t.mainErrors.noDefaultBranch
    case 'draft-pr-unknown':
      return t.reviewMain.draftPrUnknown
    case 'edit-pr-unknown':
      return t.reviewMain.editPrUnknown
    case 'push':
      return pushFailureText(reason.reason)
    case 'github':
      return githubFailureText(reason.reason)
  }
}

const blockedText = (blocked: CommitBlocked): string => {
  const t = getT()
  return blocked === 'conflict-pending'
    ? t.syncMain.conflictPending(t.mainErrors.thenSend)
    : t.syncMain.midMerge(t.mainErrors.thenSend)
}

/** 내 수정을 보내지 못한 이유 → 문장 */
export const shareRefusalText = (reason: ShareRefusal): string => {
  const t = getT()
  const s = t.syncMain
  switch (reason.kind) {
    case 'no-vault':
      return t.common.noVault
    case 'read-only-folder':
      return t.vaultMain.readOnlyFolder
    case 'sending':
      return s.sending
    case 'conflict':
      return s.conflict
    case 'draft-waiting':
      return s.draftWaiting
    case 'ingest-running':
      return s.ingestRunning
    case 'login-needed':
      return s.loginNeeded
    case 'not-linked':
      return s.notLinked
    case 'pull-before-send':
      return s.pullBeforeSend
    case 'nothing-to-send':
      return s.nothingToSend
    case 'blocked':
      return blockedText(reason.blocked)
    case 'sync':
      return syncFailureText(reason.reason)
    case 'share':
      return shareFailureText(reason.reason)
  }
}

const conflictFailureText = (reason: ConflictFailure): string =>
  reason === 'pick-unavailable' ? getT().syncMain.pickUnavailable : getT().syncMain.bothUnreadable

export const IDLE_SYNC: SyncState = {
  received: 0,
  conflicts: [],
  at: null,
  error: null,
  running: false,
  ahead: 0,
  aheadFiles: [],
  newDocs: [],
  behind: 0,
  shared: null,
  skipped: null,
  held: null,
  via: null
}

/** Rust 상태 → 화면 상태(실패는 문장으로) */
export const syncStateOf = (state: RustSyncState): SyncState => ({
  ...state,
  error: state.error === null ? null : syncFailureText(state.error)
})

const remoteOf = (status: RustRemoteStatus | null): RemoteStatus =>
  status === null
    ? null
    : {
        url: status.url,
        webUrl: status.webUrl,
        ...(status.public === undefined ? {} : { public: status.public })
      }

const pushResult = (
  outcome: { status: 'pushed' } | { status: 'failed'; reason: PushFailure },
  via: 'push' | 'connect'
): PushResult =>
  outcome.status === 'pushed'
    ? { ok: true }
    : { ok: false, reason: pushFailureText(outcome.reason, via) }

/** 명령 자체가 거절되면(보관함 없음·앱 git 손상) 그 사유 문장 */
const rejected = (err: unknown): { ok: false; reason: string } => ({
  ok: false,
  reason: vaultErrorText(err)
})

export const syncApi = {
  githubAuthState: async () => {
    const state = await commands.githubAuthState()
    return state.login === null
      ? { loggedIn: state.loggedIn }
      : { loggedIn: state.loggedIn, login: state.login }
  },
  githubAuthStart: async (): Promise<GithubAuthStart> => {
    const out = await commands.githubAuthStart()
    return out.status === 'started'
      ? { ok: true, userCode: out.userCode, verificationUri: out.verificationUri }
      : { ok: false, reason: authFailureText(out.reason) }
  },
  githubAuthFinish: async () => {
    const out = await commands.githubAuthFinish()
    return out.status === 'signed-in'
      ? ({ ok: true } as const)
      : ({ ok: false, reason: authFailureText(out.reason) } as const)
  },
  githubSignOut: () => commands.githubSignOut(),
  syncVault: async (): Promise<SyncState> => {
    try {
      return syncStateOf(await commands.syncVault())
    } catch (err) {
      return { ...IDLE_SYNC, error: vaultErrorText(err) }
    }
  },
  getSyncState: async (): Promise<SyncState> => syncStateOf(await commands.getSyncState()),
  shareEdits: async (include?: string[]): Promise<ShareEditsResult> => {
    try {
      const out = await commands.shareEdits(include ?? [])
      return out.status === 'sent'
        ? { ok: true, url: out.url, added: out.added }
        : { ok: false, reason: shareRefusalText(out.reason) }
    } catch (err) {
      return rejected(err)
    }
  },
  onSyncChanged: (listener: (state: SyncState) => void) =>
    subscribe<RustSyncState>('vault:sync-changed', (state) => listener(syncStateOf(state))),
  readConflict: async (path: string): Promise<ConflictSides | { error: string }> => {
    try {
      const out = await commands.readConflict(path)
      return out.status === 'sides' ? out.sides : { error: conflictFailureText(out.reason) }
    } catch (err) {
      return { error: vaultErrorText(err) }
    }
  },
  resolveConflict: async (path: string, pick: 'team' | 'mine') => {
    try {
      const out = await commands.resolveConflict(path, pick)
      return out.status === 'done'
        ? ({ ok: true, remaining: out.remaining } as const)
        : ({ ok: false, reason: conflictFailureText(out.reason) } as const)
    } catch (err) {
      return rejected(err)
    }
  },
  getRemote: async (): Promise<RemoteStatus> => remoteOf(await commands.getRemote()),
  connectRemote: async (url: string): Promise<PushResult> => {
    try {
      return pushResult(await commands.connectRemote(url), 'connect')
    } catch (err) {
      return rejected(err)
    }
  },
  pushRemote: async (): Promise<PushResult> => {
    try {
      return pushResult(await commands.pushRemote(), 'push')
    } catch (err) {
      return rejected(err)
    }
  },
  disconnectRemote: async (): Promise<RemoteStatus> => remoteOf(await commands.disconnectRemote())
} satisfies Partial<AppApi>
