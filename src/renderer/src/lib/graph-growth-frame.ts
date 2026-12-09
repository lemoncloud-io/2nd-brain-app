// 성장 재생을 프레임마다 "바뀐 것만" 만지게 하는 일정 — three·DOM 없이 수만 다룬다.
// 전체가 퍼지는 비율(growthSpread)은 모든 점에 같으니 그리는 쪽이 셰이더 uniform 하나로 곱한다. 그러면 한 프레임에
// 손댈 것은 (1) 이번에 태어난 점, (2) 아직 자리를 잡는 중인 점(태어나고 SETTLE_SECONDS 안, 첫 점은 FIRST_SECONDS 안),
// (3) 이번에 자리를 다 잡은 점, (4) 이번에 자란 선뿐이다. 기록은 태어난 차례(시각 오름차순)라 커서 셋이면 된다
import { GROWTH, isLinkGrown, pairKey, type GrowthPlan } from './graph-growth'

/** 태어난 점이 제자리에 다 서는 데 걸리는 시간 — growthPosition 의 u 분모 */
export const SETTLE_SECONDS = 1.6
/** 첫 점이 밀려나는 시간 — growthPosition 의 index 0 */
export const FIRST_SECONDS = GROWTH.duration * 0.6

/** 재생 중에 한 번이라도 그려지는 선과 그 선이 나타나는 시각 — 호버가 없을 때의 규칙(graph-lines linkLook) */
export type LinkCue = { k: number; at: number }

/**
 * 선 차례 k(양끝 id)마다 나타나는 시각 — 가지 선은 양끝이 다 태어날 때, 개요 선은 그 뒤 lateLinksAt 부터.
 * 계획 밖 점에 닿거나 가지도 개요 선도 아닌 선은 재생 중에 안 그린다. 시각 오름차순(같으면 k 순)
 */
export const linkCues = (
  plan: GrowthPlan,
  ends: [string, string][],
  quiet: Set<string>
): LinkCue[] => {
  const cues: LinkCue[] = []
  ends.forEach(([a, b], k) => {
    const ra = plan.byId.get(a)
    const rb = plan.byId.get(b)
    if (!ra || !rb) return
    const key = pairKey(a, b)
    const branch = plan.tree.has(key)
    if (!branch && !quiet.has(key)) return
    const both = Math.max(ra.born, rb.born)
    cues.push({ k, at: branch ? both : Math.max(both, GROWTH.lateLinksAt) })
  })
  return cues.sort((x, y) => x.at - y.at || x.k - y.k)
}

/** 프레임 사이에 들고 가는 자리 — 모두 기록·선 신호 배열의 차례 */
export type GrowthCursor = { born: number; settled: number; link: number }

export const startCursor = (): GrowthCursor => ({ born: 0, settled: 1, link: 0 })

/** [from, to) 구간 */
export type Span = { from: number; to: number }

/** 이 프레임에 손댈 것 — 기록 차례 구간과 선 신호 구간. first 는 첫 점(기록 0)이 아직 움직이나 */
export type GrowthStep = {
  born: Span
  settling: Span
  settledNow: Span
  links: Span
  first: boolean
}

/**
 * 시각 t 까지 커서를 민다. 기록 0(첫 점)은 FIRST_SECONDS 까지 따로 움직이므로 settling 구간에서 빼고 first 로 알린다.
 * 같은 t 로 다시 부르면 빈 구간만 나온다
 */
export const growthStep = (
  plan: GrowthPlan,
  cues: LinkCue[],
  cursor: GrowthCursor,
  t: number
): GrowthStep => {
  const records = plan.records
  const bornFrom = cursor.born
  while (cursor.born < records.length && records[cursor.born]!.born <= t) cursor.born += 1
  const settledFrom = cursor.settled
  while (cursor.settled < cursor.born && t - records[cursor.settled]!.born >= SETTLE_SECONDS)
    cursor.settled += 1
  const linkFrom = cursor.link
  while (cursor.link < cues.length && cues[cursor.link]!.at <= t) cursor.link += 1
  return {
    born: { from: bornFrom, to: cursor.born },
    settling: { from: Math.max(1, cursor.settled), to: cursor.born },
    settledNow: { from: settledFrom, to: cursor.settled },
    links: { from: linkFrom, to: cursor.link },
    first: records.length > 0 && cursor.born > 0
  }
}

/** 시각 t 에 이미 나타난 선인가 — 커서를 쓰지 않는 전수 규칙(시험이 증분과 맞댄다) */
export const isCueShown = (
  plan: GrowthPlan,
  a: string,
  b: string,
  quiet: Set<string>,
  t: number
): boolean =>
  isLinkGrown(plan, a, b, t) && (plan.tree.has(pairKey(a, b)) || quiet.has(pairKey(a, b)))
