// 3D 그래프 무대 소품 — 가운데 로고 메달리온, 로고 둘레 빛무리, 기울어 도는 궤도 링 둘.
// 기본 화면에 늘 떠 있고, 성장 재생이 링을 펼친다. 색은 무대(`STAGE[stage].growth`)가 정한다.
//
// constellation.js(makeOrbitals)를 TS 로 옮기고 낮 무대용 보통 합성을 더했다 —
// 원본: AIS-OS `.claude/skills/3d-brain/assets/template/src/`
//
// MIT License
//
// Copyright (c) 2026 Nate Herk
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.
import {
  AdditiveBlending,
  BufferAttribute,
  BufferGeometry,
  CanvasTexture,
  Color,
  ExtrudeGeometry,
  Group,
  Line,
  LineBasicMaterial,
  Mesh,
  MeshBasicMaterial,
  NormalBlending,
  Shape,
  SphereGeometry,
  Sprite,
  SpriteMaterial,
  SRGBColorSpace,
  Vector3
} from 'three'
import type { GrowthLook } from './graph-3d-look'
import { LOGO_SHEET, LOGO_SHEETS } from './logo'

export type GrowthFrame = {
  /** 연출 시각(초) */
  t: number
  /** 링이 펼쳐진 정도 0~1 */
  reveal: number
  /** 전체 진하기 0~1 */
  fade: number
  /** 움직일지 — 움직임 줄이기 설정이면 멈춘 채로 둔다 */
  motion: boolean
  /** 카메라 자리 — 링이 옆으로 누운 각도를 잰다 */
  eye: { x: number; y: number; z: number }
}

/**
 * 링이 카메라 쪽으로 얼마나 펼쳐져 보이나 0~1 — 링 면이 시선과 나란하면(옆으로 누우면) 화면을
 * 가로지르는 곧은 선 하나가 되어 그래프의 선으로 읽힌다. 그 각도에서는 링을 지운다
 */
export const ringFacing = (normal: Vector3, eye: Vector3): number => {
  const face = Math.abs(normal.dot(eye.clone().normalize()))
  return Math.min(1, Math.max(0, (face - 0.15) / 0.3))
}

export type GrowthStage = {
  group: Group
  update: (frame: GrowthFrame) => void
  dispose: () => void
}

/** 빛무리 그림 — 가운데 색에서 투명으로 둥글게 */
const haloTexture = (color: string): CanvasTexture | null => {
  const canvas = document.createElement('canvas')
  canvas.width = 128
  canvas.height = 128
  const context = canvas.getContext('2d')
  if (!context) return null
  const { r, g, b } = new Color(color)
  const rgb = `${Math.round(r * 255)},${Math.round(g * 255)},${Math.round(b * 255)}`
  const glow = context.createRadialGradient(64, 64, 0, 64, 64, 64)
  glow.addColorStop(0, `rgba(${rgb},1)`)
  glow.addColorStop(0.25, `rgba(${rgb},0.3)`)
  glow.addColorStop(1, `rgba(${rgb},0)`)
  context.fillStyle = glow
  context.fillRect(0, 0, 128, 128)
  const texture = new CanvasTexture(canvas)
  texture.colorSpace = SRGBColorSpace
  return texture
}

/**
 * 로고 한 장 — 둥근 모서리 사각 판(lib/logo.ts 의 비율 그대로: 한 변 120 에 모서리 30). 세 장이 지오메트리
 * 하나를 같이 쓰고, 대각선으로 비켜 놓고 앞뒤로 살짝 띄운다(뒤 장이 Coral, 맨 앞이 Teal — 랜딩 SVG 의 그리는 순서)
 */
/** 타일 두께(한 변 대비)와 옆면 밝기(앞면 대비) */
const SHEET_DEPTH = 0.2
const SHEET_SIDE_SHADE = 0.72
/** 세 장을 앞뒤로 띄우는 간격(한 변 대비) — 두께보다 넓어야 장 사이로 틈이 보인다 */
const SHEET_GAP = 0.3
/**
 * 로고가 서 있는 각도와 고개를 젓는 폭(rad). 한 바퀴 돌리지 않는다 — 옆모습에서는 로고가 아니라 막대 셋이다.
 * 서 있는 각도부터 옆면이 보이고, 가장 많이 돌아가도 55° 를 넘지 않는다
 */
export const LOGO_REST = -0.45
export const LOGO_SWAY = 0.5

const sheetGeometry = (side: number): ExtrudeGeometry => {
  const half = side / 2
  const r = side * (LOGO_SHEET.corner / LOGO_SHEET.size)
  const shape = new Shape()
  shape.moveTo(-half + r, -half)
  shape.lineTo(half - r, -half)
  shape.absarc(half - r, -half + r, r, -Math.PI / 2, 0, false)
  shape.lineTo(half, half - r)
  shape.absarc(half - r, half - r, r, 0, Math.PI / 2, false)
  shape.lineTo(-half + r, half)
  shape.absarc(-half + r, half - r, r, Math.PI / 2, Math.PI, false)
  shape.lineTo(-half, -half + r)
  shape.absarc(-half + r, -half + r, r, Math.PI, Math.PI * 1.5, false)
  // 두께가 있는 타일 — 종잇장 두께면 고개를 돌릴 때 색 실 세 가닥으로 보인다
  const depth = side * SHEET_DEPTH
  const geometry = new ExtrudeGeometry(shape, { depth, bevelEnabled: false, curveSegments: 16 })
  geometry.translate(0, 0, -depth / 2)
  // 옆면을 한 단 어둡게 — 조명 없는 재질이라 그대로면 앞면과 옆면이 한 색으로 붙어 두께가 안 읽힌다.
  // 꼭짓점 색이 재질 색에 곱해지므로 세 장이 지오메트리 하나를 그대로 같이 쓴다(묶음 0 = 앞뒤 면, 1 = 옆면)
  const count = geometry.getAttribute('position').count
  const shade = new Float32Array(count * 3).fill(1)
  for (const { start, count: length, materialIndex } of geometry.groups) {
    if (materialIndex !== 1) continue
    shade.fill(SHEET_SIDE_SHADE, start * 3, (start + length) * 3)
  }
  geometry.setAttribute('color', new BufferAttribute(shade, 3))
  geometry.clearGroups()
  return geometry
}

/**
 * 구 반지름(`globeRadius`)에 맞춘 무대 소품. 링은 구 바깥에, 로고는 구 가운데 작게.
 * 재질은 전부 안개를 받지 않는다 — 낮 무대 안개가 가운데 로고를 바탕색으로 지운다
 */
export const makeGrowthStage = (look: GrowthLook, radius: number): GrowthStage => {
  const blending = look.additive ? AdditiveBlending : NormalBlending
  const group = new Group()
  const owned: { dispose: () => void }[] = []

  const ringRadii = [radius * 1.45, radius * 1.55]
  const rings = ringRadii.map((ringRadius, i) => {
    const points = Array.from({ length: 241 }, (_, j) => {
      const a = (j / 240) * Math.PI * 2
      return new Vector3(Math.cos(a) * ringRadius, Math.sin(a) * ringRadius, 0)
    })
    const geometry = new BufferGeometry().setFromPoints(points)
    const material = new LineBasicMaterial({
      color: look.rings[i],
      transparent: true,
      opacity: look.ringAlpha,
      depthWrite: false,
      fog: false,
      toneMapped: false
    })
    const ring = new Line(geometry, material)
    ring.rotation.set(i ? 0.9 : -0.5, i ? -0.45 : 0.4, 0.2)
    const beadGeometry = new SphereGeometry(Math.max(2, radius * 0.012), 10, 8)
    const beadMaterial = new MeshBasicMaterial({
      color: look.bead,
      transparent: true,
      fog: false,
      toneMapped: false
    })
    const bead = new Mesh(beadGeometry, beadMaterial)
    ring.add(bead)
    group.add(ring)
    owned.push(geometry, material, beadGeometry, beadMaterial)
    return { ring, bead, material, beadMaterial, radius: ringRadius }
  })

  // 로고 전체 폭 0.09R — 더 크면 그래프 한가운데에서 점보다 로고가 먼저 읽힌다
  const side = (radius * 0.09 * LOGO_SHEET.size) / LOGO_SHEET.span
  const step = (side * LOGO_SHEET.step) / LOGO_SHEET.size
  const sheetShape = sheetGeometry(side)
  const sheetMaterials = LOGO_SHEETS.map(
    (sheet) =>
      new MeshBasicMaterial({
        color: sheet.color,
        vertexColors: true,
        // 불투명하게 그린다 — 반투명한 두꺼운 타일 셋은 그리는 순서가 프레임마다 뒤집혀 깜빡인다.
        // 평면 로고의 비침(.92)은 겹친 자리를 보이려는 것인데, 여기서는 실제 앞뒤가 그 일을 한다
        transparent: false,
        fog: false,
        toneMapped: false
      })
  )
  const medallion = new Group()
  sheetMaterials.forEach((material, i) => {
    const piece = new Mesh(sheetShape, material)
    // 화면 y 는 위가 + — SVG 의 왼쪽 위(Coral)에서 오른쪽 아래(Teal)로
    piece.position.set((i - 1) * step, (1 - i) * step, (i - 1) * side * SHEET_GAP)
    medallion.add(piece)
  })
  group.add(medallion)
  owned.push(sheetShape, ...sheetMaterials)

  const texture = haloTexture(look.halo)
  const haloMaterial = texture
    ? new SpriteMaterial({
        map: texture,
        transparent: true,
        opacity: look.haloAlpha,
        depthWrite: false,
        blending,
        fog: false,
        toneMapped: false
      })
    : null
  if (texture && haloMaterial) {
    const halo = new Sprite(haloMaterial)
    halo.scale.set(radius * 0.6, radius * 0.6, 1)
    group.add(halo)
    owned.push(texture, haloMaterial)
  }

  return {
    group,
    update: ({ t, reveal, fade, motion, eye }) => {
      const spin = motion ? t : 0
      const view = new Vector3(eye.x, eye.y, eye.z)
      const normal = new Vector3()
      // 로고는 살짝 기울인 채 천천히 고개를 젓는다 — 16초에 한 번 오가고, 움직임 줄이기면 서 있는 각도 그대로다
      medallion.rotation.set(0.3, LOGO_REST + Math.sin(spin * 0.4) * LOGO_SWAY, 0)
      sheetMaterials.forEach((material) => {
        // 다 보일 때만 불투명 — 스며들고 물러나는 동안에만 섞어 그린다
        material.transparent = fade < 1
        material.opacity = fade
      })
      if (haloMaterial)
        // 빛무리는 숨 쉬게 하지 않는다 — 밤 무대에서는 번짐을 거쳐 로고 둘레가 깜빡이는 것으로 보인다
        haloMaterial.opacity = look.haloAlpha * fade
      const open = Math.min(1, Math.max(0, reveal))
      rings.forEach(({ ring, bead, material, beadMaterial, radius: ringRadius }, i) => {
        ring.visible = open > 0.01
        ring.scale.setScalar(0.2 + 0.8 * open)
        ring.rotation.z = 0.2 + spin * (i ? -0.018 : 0.012)
        bead.position.set(
          Math.cos(spin * 0.16 + i * 2) * ringRadius,
          Math.sin(spin * 0.16 + i * 2) * ringRadius,
          0
        )
        ring.updateMatrixWorld()
        const facing = ringFacing(ring.getWorldDirection(normal), view)
        material.opacity = look.ringAlpha * open * fade * facing
        beadMaterial.opacity = open * fade * facing
      })
    },
    dispose: () => {
      group.removeFromParent()
      for (const item of owned) item.dispose()
    }
  }
}
