// 보관함 곁일 어댑터(플랜 s37) — 시작 체크리스트(getJourney)·트리 배지(getVaultChanges)·기본 줄기 되돌리기(restoreVault)·새 창 열기.
// 판정은 Rust 가 하고 거절은 종류로 온다 — 문장은 여기서 사전으로(옛 판 main 이 내던 문장과 같은 키)
import type { AppApi, RestoreResult } from '../../../../shared/ipc-contract'
import {
  commands,
  type NewWindowOutcome,
  type RestoreOutcome,
  type RestoreRefusal
} from '../../../../shared/ipc/bindings'
import { DETAIL_MARK } from '../../../../shared/engine-failure'
import { getT } from '../i18n'

const refusalText = (reason: RestoreRefusal): string => {
  const t = getT()
  switch (reason.kind) {
    case 'no-vault':
      return t.vaultMain.noOpenVault
    case 'read-only-folder':
      return t.vaultMain.readOnlyFolder
    case 'git-missing':
      return t.mainErrors.appDamaged
    case 'no-default-branch':
      return t.mainErrors.noDefaultBranch
    case 'draft':
      return t.syncMain.restoreDraft
    case 'pick':
      return t.syncMain.restorePick
    case 'foreign':
      return t.syncMain.restoreForeign
    case 'busy':
      return t.syncMain.restoreBusy
    case 'local':
      return t.syncMain.restoreLocal(reason.files.join(', '))
    case 'switch':
      return t.syncMain.restoreSwitch
    case 'carry':
      return t.syncMain.restoreCarry
    case 'failed':
      return `${t.vaultSettings.restoreFailed}${DETAIL_MARK}${reason.detail}`
  }
}

const restoreResult = (outcome: RestoreOutcome): RestoreResult =>
  outcome.status === 'refused'
    ? { status: 'refused', reason: refusalText(outcome.reason) }
    : outcome

const newWindowResult = (outcome: NewWindowOutcome): { opened: boolean; error?: string } => {
  const t = getT().vaultMain
  switch (outcome.status) {
    case 'cancelled':
      return { opened: false }
    case 'opened':
      return { opened: true }
    case 'not-vault':
      return {
        opened: false,
        error:
          outcome.missing.length > 0
            ? t.notVault(outcome.missing.join('·'), outcome.dir)
            : `${t.openUnknown} (${outcome.dir})`
      }
    case 'spawn-failed':
      return { opened: false, error: t.newWindowFailed }
  }
}

export const vaultExtrasApi = {
  getJourney: () => commands.vaultGetJourney(),
  getVaultChanges: () => commands.vaultGetChanges(),
  restoreVault: async (confirmed) => restoreResult(await commands.vaultRestore(confirmed === true)),
  openVaultInNewWindow: async () => newWindowResult(await commands.vaultOpenInNewWindow())
} satisfies Pick<AppApi, 'getJourney' | 'getVaultChanges' | 'restoreVault' | 'openVaultInNewWindow'>
