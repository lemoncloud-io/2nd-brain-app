// 점을 InstancedMesh 하나로 그린다 — 점마다 물체·재질·지오메트리를 만들지 않고 버퍼 칸에 자리·크기·색을 적는다.
// 그리기 호출이 점 수와 무관하게 하나다. 집기(호버·클릭)는 같은 메시에 광선을 쏴서 그린 구와 똑같은 범위를 쓴다
import {
  DynamicDrawUsage,
  InstancedBufferAttribute,
  InstancedMesh,
  MeshBasicMaterial,
  Ray,
  Raycaster,
  ShaderChunk,
  SphereGeometry,
  Vector2,
  Vector3,
  type Camera,
  type Color
} from 'three'

/** 성장 재생에서 전체가 퍼진 정도 — 점·선 셰이더가 같은 값을 곱한다. 평소에는 1 */
export type Spread = { value: number }

/**
 * 점 재질이 칸의 자리(평행이동)에만 퍼짐을 곱하게 한다 — 반지름은 그대로. 퍼짐이 모든 점에 같으니 재생 중
 * 매 프레임 모든 점의 자리를 다시 적지 않아도 된다
 */
const spreadPoints = (material: MeshBasicMaterial, spread: Spread): void => {
  material.onBeforeCompile = (shader): void => {
    shader.uniforms['uSpread'] = spread
    shader.vertexShader = shader.vertexShader
      .replace('void main() {', 'uniform float uSpread;\nvoid main() {')
      .replace(
        '#include <project_vertex>',
        ShaderChunk.project_vertex.replace(
          'mvPosition = instanceMatrix * mvPosition;',
          'mvPosition = instanceMatrix * mvPosition;\n\tmvPosition.xyz += instanceMatrix[ 3 ].xyz * ( uSpread - 1.0 );'
        )
      )
  }
  material.customProgramCacheKey = (): string => 'doki-spread-points'
}

export type NodeInstances = {
  mesh: InstancedMesh
  /** 차례 i 점의 자리와 반지름 — 숨긴 점은 반지름 0(그리지도 집히지도 않는다) */
  place: (i: number, x: number, y: number, z: number, radius: number) => void
  paint: (i: number, color: Color) => void
  /** 적은 칸을 다음 그리기에 올린다 */
  flush: () => void
  dispose: () => void
}

/** 점 count 개를 담을 메시 — 구는 반지름 1 하나를 같이 쓰고 칸마다 늘인다 */
export const makeNodeInstances = (
  count: number,
  detail: [number, number],
  spread: Spread = { value: 1 }
): NodeInstances => {
  const geometry = new SphereGeometry(1, detail[0], detail[1])
  // 조명을 받지 않는 재질이라야 별처럼 타고 번짐이 먹는다 — 색은 칸마다(instanceColor) 곱한다
  const material = new MeshBasicMaterial({ color: 0xffffff, toneMapped: false })
  spreadPoints(material, spread)
  const mesh = new InstancedMesh(geometry, material, count)
  mesh.instanceMatrix.setUsage(DynamicDrawUsage)
  const colors = new InstancedBufferAttribute(new Float32Array(count * 3), 3)
  colors.setUsage(DynamicDrawUsage)
  mesh.instanceColor = colors
  // 점이 구 전체에 퍼져 있어 통째 거르기는 득이 없다 — 경계 구를 매번 다시 재지 않게 끈다
  mesh.frustumCulled = false
  const matrices = mesh.instanceMatrix.array as Float32Array
  const tint = colors.array as Float32Array
  let moved = false
  return {
    mesh,
    place: (i, x, y, z, radius) => {
      const o = i * 16
      matrices[o] = radius
      matrices[o + 1] = 0
      matrices[o + 2] = 0
      matrices[o + 3] = 0
      matrices[o + 4] = 0
      matrices[o + 5] = radius
      matrices[o + 6] = 0
      matrices[o + 7] = 0
      matrices[o + 8] = 0
      matrices[o + 9] = 0
      matrices[o + 10] = radius
      matrices[o + 11] = 0
      matrices[o + 12] = x
      matrices[o + 13] = y
      matrices[o + 14] = z
      matrices[o + 15] = 1
      moved = true
    },
    paint: (i, color) => {
      tint[i * 3] = color.r
      tint[i * 3 + 1] = color.g
      tint[i * 3 + 2] = color.b
      colors.needsUpdate = true
    },
    flush: () => {
      if (!moved) return
      mesh.instanceMatrix.needsUpdate = true
      // 집기가 쓰는 경계 구 — 점이 움직였으면 다음 집기 때 다시 잰다
      mesh.boundingSphere = null
      moved = false
    },
    dispose: () => {
      geometry.dispose()
      material.dispose()
      mesh.dispose()
      mesh.removeFromParent()
    }
  }
}

const caster = new Raycaster()
const ndc = new Vector2()
const hit = new Vector3()

/**
 * 캔버스 안 픽셀 (x, y) 아래 가장 가까운 점의 차례 — 없으면 null. 그린 구(반지름 × 지금 배율)에 그대로 광선을 쏘므로
 * 집히는 범위가 그린 점과 같고, 반지름 0 으로 숨긴 점은 집히지 않는다
 */
export const pickInstance = (
  mesh: InstancedMesh,
  camera: Camera,
  x: number,
  y: number,
  width: number,
  height: number,
  spread = 1
): number | null => {
  if (width === 0 || height === 0) return null
  ndc.set((x / width) * 2 - 1, -(y / height) * 2 + 1)
  caster.setFromCamera(ndc, camera)
  if (spread === 1) return caster.intersectObject(mesh, false)[0]?.instanceId ?? null
  // 재생 중 — 그린 자리가 칸 자리 × 퍼짐이라 메시 광선 검사가 못 맞힌다. 같은 구에 광선을 직접 쏜다
  return pickSpread(mesh, caster.ray, spread)
}

/** 칸마다 (자리 × 퍼짐, 반지름) 구와 광선이 처음 닿는 칸 — 반지름 0 은 건너뛴다 */
const pickSpread = (mesh: InstancedMesh, ray: Ray, spread: number): number | null => {
  const m = mesh.instanceMatrix.array as Float32Array
  let best: number | null = null
  let near = Infinity
  for (let i = 0; i < mesh.count; i += 1) {
    const r = m[i * 16]!
    if (r === 0) continue
    hit.set(m[i * 16 + 12]! * spread, m[i * 16 + 13]! * spread, m[i * 16 + 14]! * spread)
    const d = ray.distanceSqToPoint(hit)
    if (d > r * r) continue
    const along = hit.sub(ray.origin).dot(ray.direction)
    if (along > 0 && along < near) {
      near = along
      best = i
    }
  }
  return best
}
