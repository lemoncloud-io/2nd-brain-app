// 미니앱 고장 까닭 → 화면 문장(사전 miniApp.problem)
import type { MiniAppProblem } from '../../../shared/ipc-contract'
import { getT } from './i18n'

/** 고장 까닭 → 화면 문장 */
export const problemText = (problem: MiniAppProblem): string => {
  const p = getT().miniApp.problem
  switch (problem.kind) {
    case 'missing':
      return p.missing
    case 'too-large':
      return p.tooLarge
    case 'not-json':
      return p.notJson
    case 'version':
      return p.version
    case 'bad-id':
      return p.badId
    case 'id-mismatch':
      return p.idMismatch
    case 'bad-title':
      return p.badTitle
    case 'bad-entry':
      return p.badEntry
    case 'entry-missing':
      return p.entryMissing
    case 'no-dist':
      return p.noDist
    case 'unsupported-permission':
      return p.unsupportedPermission(problem.name)
    case 'not-inside':
      return p.notInside
  }
}
