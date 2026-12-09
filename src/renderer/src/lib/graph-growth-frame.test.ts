import { describe, expect, it } from 'vitest'
import { GROWTH, isNodeGrown, planGrowth } from './graph-growth'
import { linkLook } from './graph-lines'
import { growthStep, isCueShown, linkCues, SETTLE_SECONDS, startCursor } from './graph-growth-frame'

/** 결정적 무작위 그래프 — 점 n 개, 선 m 개 */
const graph = (
  n: number,
  m: number
): { nodes: { id: string; community: number }[]; links: [string, string][] } => {
  let seed = 7
  const rand = (): number => {
    seed = (seed * 16807) % 2147483647
    return seed / 2147483647
  }
  const nodes = Array.from({ length: n }, (_, i) => ({ id: `n${i}`, community: i % 5 }))
  const links: [string, string][] = []
  for (let k = 0; k < m; k += 1) {
    const a = Math.floor(rand() * n)
    let b = Math.floor(rand() * n)
    if (b === a) b = (a + 1) % n
    links.push([`n${a}`, `n${b}`])
  }
  return { nodes, links }
}

describe('growth frame schedule', () => {
  const { nodes, links } = graph(400, 900)
  // 계획 밖 점 몇 개 — 필터로 숨은 점은 계획에 들지 않는다
  const planned = nodes.filter((_, i) => i % 13 !== 0)
  const plan = planGrowth(
    planned,
    links.map(([source, target]) => ({ source, target }))
  )
  const quiet = new Set(
    links.filter((_, k) => k % 4 === 0).map(([a, b]) => (a < b ? `${a}|${b}` : `${b}|${a}`))
  )
  const cues = linkCues(plan, links, quiet)

  it('matches the old every-frame scan of points and links at every frame', () => {
    const cursor = startCursor()
    const born = new Set<string>()
    const shownLinks = new Set<number>()
    for (let frame = 0; frame <= GROWTH.duration * 60; frame += 1) {
      const t = frame / 60
      const step = growthStep(plan, cues, cursor, t)
      for (let r = step.born.from; r < step.born.to; r += 1) born.add(plan.records[r]!.id)
      for (let c = step.links.from; c < step.links.to; c += 1) shownLinks.add(cues[c]!.k)
      // 옛 규칙: 전 점을 isNodeGrown 으로, 전 선을 linkLook 으로 다시 묻는다
      if (frame % 37 !== 0 && frame !== GROWTH.duration * 60) continue
      const allBorn = planned.filter((n) => isNodeGrown(plan, n.id, t)).map((n) => n.id)
      expect([...born].sort()).toEqual(allBorn.sort())
      const visible = (id: string): boolean => isNodeGrown(plan, id, t)
      const allLinks = links
        .map(([a, b], k) => (linkLook(a, b, true, visible, null, quiet, { plan, t }) ? k : -1))
        .filter((k) => k >= 0)
      expect([...shownLinks].sort((x, y) => x - y)).toEqual(allLinks)
    }
  })

  it('touches each point only while it is born or settling', () => {
    const cursor = startCursor()
    let touched = 0
    let frames = 0
    for (let frame = 0; frame <= GROWTH.duration * 60; frame += 1) {
      const t = frame / 60
      const step = growthStep(plan, cues, cursor, t)
      touched += step.settling.to - step.settling.from + (step.first ? 1 : 0)
      frames += 1
      for (let r = step.settling.from; r < step.settling.to; r += 1)
        expect(t - plan.records[r]!.born).toBeLessThan(SETTLE_SECONDS)
    }
    // 매 프레임 태어난 점 전부를 훑으면 평균이 점 수의 절반을 넘는다 — 증분은 그보다 한참 적다
    expect(touched / frames).toBeLessThan(plan.records.length / 4)
  })

  it('hands out nothing new for a repeated time', () => {
    const cursor = startCursor()
    growthStep(plan, cues, cursor, 7)
    const again = growthStep(plan, cues, cursor, 7)
    expect(again.born.to - again.born.from).toBe(0)
    expect(again.links.to - again.links.from).toBe(0)
    expect(again.settledNow.to - again.settledNow.from).toBe(0)
  })

  it('agrees with the full cue rule for links of unplanned points', () => {
    for (const [a, b] of links)
      if (!plan.byId.has(a) || !plan.byId.has(b))
        expect(isCueShown(plan, a, b, quiet, GROWTH.duration)).toBe(false)
  })
})
