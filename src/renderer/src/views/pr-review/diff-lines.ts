// 확인 요청 줄 그리기의 순수 부분 — 줄 바탕·한 번에 그릴 줄·처음 펼칠 파일 수
import type { PrDiffLine, PrFile } from '../../../../shared/ipc-contract'

/** 처음부터 펼쳐 그리는 파일 수 — 나머지는 접어 두고 누르면 그린다 */
export const OPEN_FILES = 5

/** 한 번에 그리는 줄 수 */
export const PAGE_LINES = 300

/** 줄 종류 → 바탕 — 바뀐 줄만 칠한다 */
export const lineTone = (kind: PrDiffLine['kind']): string =>
  kind === 'add' ? 'bg-added/10' : kind === 'del' ? 'bg-destructive/10' : ''

/** hunk 경계를 지키며 앞에서 limit 줄 — 그릴 조각과 남은 줄 수 */
export const visibleHunks = (
  file: PrFile,
  limit: number
): { hunks: { header: string; lines: PrDiffLine[] }[]; left: number } => {
  let budget = limit
  let left = 0
  const hunks: { header: string; lines: PrDiffLine[] }[] = []
  for (const hunk of file.hunks) {
    if (budget <= 0) {
      left += hunk.lines.length
      continue
    }
    const lines = hunk.lines.slice(0, budget)
    left += hunk.lines.length - lines.length
    budget -= lines.length
    hunks.push({ header: hunk.header, lines })
  }
  return { hunks, left }
}
