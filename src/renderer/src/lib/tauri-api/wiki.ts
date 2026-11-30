// 위키 목록·문서 목록·태그·검색 어댑터(플랜 s09) — 파싱·검색은 Rust doki-wiki 가 한다.
// 맨 위 속성 오류는 종류로 오고 문장은 여기서 사전으로(옛 판 main 이 내던 문장과 같은 키)
import type { AppApi } from '../../../../shared/ipc-contract'
import {
  commands,
  type FrontmatterError,
  type LintFinding as RustLintFinding,
  type VerifyOutcome,
  type WikiListEntry_Serialize
} from '../../../../shared/ipc/bindings'
import type { LintFinding, LintReport, VerifyOutcomeLite } from '../../../../shared/wiki/lint'
import type { WikiListEntry } from '../../../../shared/ipc/wiki'
import { getT } from '../i18n'
import { orError } from './vault'

const frontmatterErrorText = (error: FrontmatterError): string =>
  error.kind === 'not-map' ? getT().wiki.frontmatterNotMap : error.message

export const toWikiListEntry = ({
  frontmatterError,
  ...entry
}: WikiListEntry_Serialize): WikiListEntry =>
  frontmatterError === undefined
    ? entry
    : { ...entry, frontmatterError: frontmatterErrorText(frontmatterError) }

/** 검색 결과 수 — 옛 판처럼 양수만, 소수는 내림. 아니면 Rust 기본(20). 0 과 1 사이는 내림해 0 → 빈 결과(옛 판과 같다) */
const limitOf = (limit: unknown): number | null =>
  typeof limit === 'number' && limit >= 1 ? Math.min(Math.floor(limit), 0xffffffff) : null

/** 구조 점검 한 줄 — 문구는 사전에서(옛 판 lintStructure 가 붙이던 것) */
const toLintFinding = (finding: RustLintFinding): LintFinding => {
  const t = getT().wiki
  if (finding.kind === 'orphan') return { ...finding, message: t.orphan }
  if (finding.kind === 'no-outlinks') return { ...finding, message: t.noOutlinks }
  return finding
}

const toVerify = (outcome: VerifyOutcome): VerifyOutcomeLite =>
  outcome.status === 'unavailable'
    ? {
        status: 'unavailable',
        reason: getT().engineMain.notVaultFolder(outcome.expected.join(', '))
      }
    : outcome

export const searchApi = {
  listWikiPages: () => orError(async () => (await commands.wikiListPages()).map(toWikiListEntry)),
  listVaultDocs: () => orError(() => commands.vaultListDocs()),
  listTags: () => orError(() => commands.wikiListTags()),
  searchWiki: (query, limit) =>
    orError(async () => {
      // 보관함 확인(없으면 그 사유)은 Rust 가 한다 — 결과 수 0 도 그 뒤에 빈 결과로
      const hits = await commands.searchWiki(query, limitOf(limit))
      return typeof limit === 'number' && limit > 0 && limit < 1 ? [] : hits
    }),
  listGraphPages: () => orError(() => commands.wikiListGraphPages()),
  unlinkedMentions: (rel) => orError(() => commands.wikiUnlinkedMentions(rel)),
  lintWiki: () =>
    orError(async (): Promise<LintReport> => {
      const report = await commands.wikiLint()
      return { structure: report.structure.map(toLintFinding), verify: toVerify(report.verify) }
    })
} satisfies Pick<
  AppApi,
  | 'listWikiPages'
  | 'listVaultDocs'
  | 'listTags'
  | 'searchWiki'
  | 'listGraphPages'
  | 'unlinkedMentions'
  | 'lintWiki'
>
