// 선을 종류(직접·추론·고른 점)마다 LineSegments 하나로 그린다 — 선마다 물체를 만들지 않는다.
// 세 묶음이 점 자리 버퍼 하나를 같이 써서 점이 움직이면 선 끝이 따라온다(선마다 자리를 다시 적지 않는다).
// 어떤 선을 그릴지는 인덱스(점 차례 쌍)로만 고른다
import {
  BufferAttribute,
  BufferGeometry,
  DynamicDrawUsage,
  LineSegments,
  type LineBasicMaterial
} from 'three'
import { isLinkKept } from './graph-focus'
import { isLinkGrown, pairKey, type GrowthPlan } from './graph-growth'

export type LinkKind = 'direct' | 'inferred' | 'focus'

/**
 * 선 재질이 자리에 퍼짐(lib/graph-instances Spread)을 곱하게 한다 — 점과 같은 값이라 선 끝이 점에 붙어 있다
 */
export const spreadLines = (material: LineBasicMaterial, spread: { value: number }): void => {
  material.onBeforeCompile = (shader): void => {
    shader.uniforms['uSpread'] = spread
    shader.vertexShader = shader.vertexShader
      .replace('void main() {', 'uniform float uSpread;\nvoid main() {')
      .replace('#include <begin_vertex>', '#include <begin_vertex>\n\ttransformed *= uSpread;')
  }
  material.customProgramCacheKey = (): string => 'doki-spread-lines'
}
export const LINK_KINDS: readonly LinkKind[] = ['direct', 'inferred', 'focus']

/**
 * 선 하나를 지금 어떻게 그릴까 — null 이면 안 그린다. 양끝 점이 다 보여야 하고, 호버 중에는 그 점에 닿은 선을
 * 전부(lib/graph-focus), 아니면 개요 선만. 연출 중에는 자라난 가지 선과 lateLinksAt 부터 개요 선(isLinkGrown).
 * 호버는 연출 중에도 이긴다. 고른 점에 닿은 선은 그 점의 색(focus), 나머지는 직접·추론 진하기
 */
export const linkLook = (
  a: string,
  b: string,
  direct: boolean,
  visible: (id: string) => boolean,
  focus: string | null,
  quiet: Set<string>,
  playback: { plan: GrowthPlan; t: number } | null
): LinkKind | null => {
  if (!visible(a) || !visible(b)) return null
  const key = pairKey(a, b)
  const plain = focus !== null ? isLinkKept(a, b, focus) : quiet.has(key)
  const grownLine = playback ? isLinkGrown(playback.plan, a, b, playback.t) : true
  const on =
    grownLine && (playback && focus === null ? playback.plan.tree.has(key) || plain : plain)
  if (!on) return null
  return focus !== null && (a === focus || b === focus) ? 'focus' : direct ? 'direct' : 'inferred'
}

export type LinkLayer = {
  lines: Record<LinkKind, LineSegments>
  /** 점 차례 i 의 자리 — 점 그리기와 같은 자리를 적는다 */
  move: (i: number, x: number, y: number, z: number) => void
  /** 보일 선을 처음부터 다시 고른다 — begin 뒤 add 를 부르고 end 로 닫는다 */
  begin: () => void
  /** 점 차례 from·to 를 잇는 선 하나를 그 종류 묶음 끝에 붙인다 */
  add: (kind: LinkKind, from: number, to: number) => void
  end: () => void
  /** 종류마다 지금 그리는 선 수 */
  count: (kind: LinkKind) => number
  /** 움직인 자리를 다음 그리기에 올린다 */
  flush: () => void
  dispose: () => void
}

/** 점 nodeCount 개·선 linkCount 개를 담을 선 묶음 셋 — 재질은 무대가 정한 것을 그대로 쓴다 */
export const makeLinkLayer = (
  nodeCount: number,
  linkCount: number,
  materials: Record<LinkKind, LineBasicMaterial>
): LinkLayer => {
  const spots = new BufferAttribute(new Float32Array(Math.max(1, nodeCount) * 3), 3)
  spots.setUsage(DynamicDrawUsage)
  const make = (kind: LinkKind): { line: LineSegments; index: BufferAttribute } => {
    const geometry = new BufferGeometry()
    geometry.setAttribute('position', spots)
    const index = new BufferAttribute(new Uint32Array(Math.max(1, linkCount) * 2), 1)
    index.setUsage(DynamicDrawUsage)
    geometry.setIndex(index)
    geometry.setDrawRange(0, 0)
    const line = new LineSegments(geometry, materials[kind])
    // 선은 구 전체에 걸쳐 있고 점이 움직인다 — 경계 구로 통째 거르지 않는다
    line.frustumCulled = false
    return { line, index }
  }
  const parts = { direct: make('direct'), inferred: make('inferred'), focus: make('focus') }
  const counts: Record<LinkKind, number> = { direct: 0, inferred: 0, focus: 0 }
  const from: Record<LinkKind, number> = { direct: 0, inferred: 0, focus: 0 }
  const xyz = spots.array as Float32Array
  let low = Infinity
  let high = -1
  const close = (kind: LinkKind): void => {
    const { line, index } = parts[kind]
    line.geometry.setDrawRange(0, counts[kind] * 2)
    if (counts[kind] > from[kind]) {
      index.addUpdateRange(from[kind] * 2, (counts[kind] - from[kind]) * 2)
      index.needsUpdate = true
    }
    from[kind] = counts[kind]
  }
  return {
    lines: { direct: parts.direct.line, inferred: parts.inferred.line, focus: parts.focus.line },
    move: (i, x, y, z) => {
      xyz[i * 3] = x
      xyz[i * 3 + 1] = y
      xyz[i * 3 + 2] = z
      if (i < low) low = i
      if (i > high) high = i
    },
    begin: () => {
      for (const kind of LINK_KINDS) {
        counts[kind] = 0
        from[kind] = 0
      }
    },
    add: (kind, a, b) => {
      const array = parts[kind].index.array as Uint32Array
      array[counts[kind] * 2] = a
      array[counts[kind] * 2 + 1] = b
      counts[kind] += 1
    },
    end: () => {
      for (const kind of LINK_KINDS) close(kind)
    },
    count: (kind) => counts[kind],
    flush: () => {
      if (high < 0) return
      spots.addUpdateRange(low * 3, (high - low + 1) * 3)
      spots.needsUpdate = true
      low = Infinity
      high = -1
    },
    dispose: () => {
      for (const kind of LINK_KINDS) {
        parts[kind].line.removeFromParent()
        parts[kind].line.geometry.dispose()
      }
    }
  }
}
