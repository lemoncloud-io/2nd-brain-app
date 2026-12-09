// 3D 그래프의 생김새 — DeusData/codebase-memory-mcp 의 graph-ui 를 그대로 옮긴 값들이다.
// 색은 묶음이 아니라 이어진 수(degree)로 준다 — 그림이 말하는 것은 "무엇이 중심인가" 다.
// 묶음은 툴바의 고르기로 본다.
import type { WikiGraph, GraphNode } from '../../../shared/wiki/graph'
import { nodeLook } from './graph-node-look'
import { getT } from './i18n'

/**
 * 무대는 테마를 따른다. 밤 무대는 레퍼런스의 별빛 그림 방식 — 가산 합성한 선과 번짐이
 * 어두운 바탕 위에서만 읽힌다. 낮 무대는 그 방식을 그대로 쓸 수 없다: 흰 바탕에 빛을
 * 더하면 선이 바탕에 묻히고 번진 점은 종이에 번진 물감이 된다. 그래서 낮에는 번짐을 끄고
 * 선을 보통 합성으로 깔고 점 색을 잉크 쪽으로 당긴다 — 같은 자료의 낮 그림이다.
 * 점 색도 밤 색을 어둡게 한 것이 아니라 낮 전용 등급표(STELLAR_DAY)를 쓴다.
 * 낮 그림은 앱의 낮 테마 그대로다(main.css `:root` — 흰 바탕·무채색·포인트 Coral): 흰 바탕 위에
 * 연결 적은 점은 옅은 회색, 많이 이어질수록 Coral 로 물들어 진해진다. 무대에 제 색을 따로 주면
 * 흰 화면 한가운데에 색 판이 박힌다.
 */
export type Stage = 'dark' | 'light'

export type StageLook = {
  /** 눈에 보여야 할 바탕색 — 문서·스크린샷에서 말하는 그 색 */
  color: string
  /**
   * 캔버스에 실제로 줄 바탕색. 번짐 합성기를 거치면 sRGB 변환이 한 번 더 먹으므로
   * 밤 무대는 color 를 그대로 주면 회색으로 뜬다 — 그보다 조금 더 검은 값을 준다.
   * 합성기가 없는 낮 무대는 보이는 색과 같다.
   */
  canvas: string
  /** 번짐을 걸지 말지 */
  bloom: boolean
  /** 점 심을 밝기 문턱 위로 태울지 — 번짐이 없는 낮 무대는 등급표 색 그대로 칠한다 */
  glow: boolean
  /**
   * 선 색과 진하기 — 페이지가 직접 건 링크는 진하게, 출처·이웃이 겹쳐 추론한 연결은 흐리게.
   * 추론한 연결이 훨씬 많아(실제 보관함에서 선 대부분) 같은 진하기로 깔면 가운데가 덩어리가 된다
   */
  link: string
  linkAlpha: { direct: number; inferred: number }
  /** 이름표 글자색과 테두리 — 바탕과 반대쪽으로 */
  label: string
  labelStroke: string
  /** 거리 안개를 걸지 — 먼 점이 바탕색으로 옅어진다. 범위는 `fogRange` 가 카메라 거리로 매번 정한다 */
  fog: boolean
  /**
   * 바탕 가장자리 색 — 가운데(`color`)에서 이 색으로 둥글게 가라앉는다. 없으면 `canvas` 한 색이다.
   * 밤 무대는 번짐이 이 일을 하므로 두지 않는다
   */
  backdropEdge?: string
  /** 성장 연출에만 뜨는 중앙 로고·궤도 링 — `lib/graph-growth-scene` 이 그린다 */
  growth: GrowthLook
}

/**
 * 성장 연출 무대 색. 밤은 가운데 빛무리를 더해(가산 합성) 번짐과 함께 태운다. 낮은 흰 바탕이라 빛을
 * 더하면 묻힌다 — 빛무리 대신 옅은 Coral 물든 자리를 둔다.
 * 중앙 로고는 두 무대 모두 로고 그대로 세 장(Coral·Saffron·Teal, `lib/logo.ts`) — 무대 색표에 두지 않는다.
 * 링은 두 무대 모두 무채색이다 — 링이 옆으로 누우면 곧은 선이 되는데, 색이 있으면 가장 진한
 * 그래프 선으로 읽힌다(없는 연결을 보이는 셈이다). 색은 링 위 구슬에만 둔다
 */
export type GrowthLook = {
  /** 빛무리를 가산 합성할지 — 낮 무대는 늘 거짓. 로고·링은 두 무대 모두 보통 합성이다 */
  additive: boolean
  /** 두 궤도 링의 색과 진하기, 링 위를 도는 구슬 색 */
  rings: [string, string]
  ringAlpha: number
  bead: string
  /** 로고 둘레의 빛무리(밤) · 물든 자리(낮) */
  halo: string
  haloAlpha: number
}

export const STAGE: Record<Stage, StageLook> = {
  dark: {
    // 앱 밤 바탕(main.css `.dark --background`) 그대로 — 바탕 그림(backdropEdge)도 두지 않는다
    color: '#0a0a0a',
    canvas: '#000001',
    bloom: true,
    glow: true,
    // 무채색 선 — 가산 합성이라 겹친 만큼 밝아진다. 색을 주면 선이 몰린 곳이 그 색 덩어리로 탄다
    link: '#8c8c8c',
    linkAlpha: { direct: 0.25, inferred: 0.06 },
    label: '#e5e5e5',
    labelStroke: 'rgba(0,0,0,0.9)',
    fog: false,
    // 무채색 링과 밤 primary-ink(Coral) 구슬, 옅은 Coral 빛무리. 가운데 로고는 세 장 그대로(lib/logo.ts).
    // 빛무리는 옅게 — 진하면 번짐을 거치며 로고 둘레에 네모난 판으로 뜬다
    growth: {
      additive: true,
      rings: ['#e5e5e5', '#bdbdbd'],
      ringAlpha: 0.14,
      bead: '#ff8d70',
      halo: '#ff7a5c',
      haloAlpha: 0.1
    }
  },
  light: {
    // 앱 바탕(main.css `--background`) 그대로 — 무대에 제 색을 주면 흰 화면 한가운데에 색 판이 박힌다
    color: '#ffffff',
    canvas: '#ffffff',
    bloom: false,
    glow: false,
    // 옅은 무채색 — 보통 합성은 겹칠수록 선 색으로 수렴하므로, 잉크 그대로 깔면
    // 선이 몰린 가운데가 검은 덩어리가 된다. 옅은 색이면 아무리 겹쳐도 이 회색에서 멈춘다
    link: '#8f8f8f',
    linkAlpha: { direct: 0.28, inferred: 0.08 },
    label: '#0a0a0a',
    labelStroke: 'rgba(255,255,255,0.92)',
    // 바탕 그림(backdropEdge)은 두지 않는다 — 가장자리가 가라앉으면 흰 앱 화면 안에서 그래프 칸만 회색 판으로 갈린다
    fog: true,
    // 옅은 무채색 링과 primary-ink(밝은 면 위 Coral 글자색) 구슬, 옅은 Coral 물든 자리.
    // 링은 소품이지 자료가 아니다 — 그래프 선보다 옅게 둔다
    growth: {
      additive: false,
      rings: ['#9a9a9a', '#b8b8b8'],
      ringAlpha: 0.3,
      bead: '#a7371b',
      halo: '#ff6b4a',
      haloAlpha: 0.08
    }
  }
}

/**
 * 거리 안개의 앞·뒤 경계 — 카메라에서 덩어리 중심까지 거리와 덩어리 반지름으로 매번 잰다.
 * 농도를 고정값으로 두면 안 된다: 안개는 카메라 거리로 지우는데, 전체 보기는 점이 많을수록
 * 카메라를 멀리 물리므로 수백 점 보관함에서는 점 전부가 바탕색이 됐다(DEBUG-09-13-00).
 * 앞면·가운데(엠블럼)는 온전하고 뒷면은 8할쯤 옅다 — 앞뒤가 같은 진하기면 껍질이 납작한
 * 원판처럼 보인다. 어느 점도 완전히 사라지지는 않는 비율이다. 반지름은 1 이상으로 —
 * 점 하나짜리 그래프에서 앞뒤 경계가 같으면 셰이더의 smoothstep 이 정의되지 않는다.
 */
export const fogRange = (distance: number, radius: number): { near: number; far: number } => {
  const r = Math.max(radius, 1)
  return { near: distance, far: distance + 1.25 * r }
}

/**
 * 빛 번짐 — UnrealBloomPass(strength, radius, threshold).
 * 레퍼런스 값은 1.45/0.6/0.3 이지만 그쪽은 노드가 2만 개라 점 하나가 화면에서 아주 작다.
 * 점이 많아질수록 번짐이 서로 겹쳐 흰 구름이 된다(수백 개 금고에서 실측) — 그래서 한 값이
 * 아니라 점 수로 고른다. 많을수록 세기를 낮추고 문턱을 올려 점의 심만 타게 한다.
 */
export type Bloom = { strength: number; radius: number; threshold: number }

export const bloomFor = (count: number): Bloom =>
  count <= 60
    ? { strength: 0.85, radius: 0.5, threshold: 0.55 }
    : count <= 300
      ? { strength: 0.38, radius: 0.35, threshold: 0.8 }
      : { strength: 0.22, radius: 0.3, threshold: 0.9 }

/** 화각 — 레퍼런스와 같다. 기본값보다 좁아 같은 거리에서 대상이 크게 잡힌다 */
export const CAMERA_FOV = 50

/** 시점 조작 — 레퍼런스(3d-brain app.js)와 같은 감속·속도, 손을 떼면 5초 뒤 저 혼자 돈다 */
export const CONTROLS = {
  dampingFactor: 0.08,
  rotateSpeed: 0.5,
  zoomSpeed: 1.5,
  minDistance: 10,
  maxDistance: 50000,
  autoRotateSpeed: 0.45,
  idleMs: 5000
}

/** 점을 깎는 면 수 — 점이 많아질수록 거칠게. 작은 점에 면을 많이 쓰면 그릴 것만 늘어난다 */
export const sphereDetail = (count: number): [number, number] =>
  count <= 800 ? [32, 24] : count <= 4000 ? [16, 12] : [10, 7]

/**
 * 호버했을 때 이웃이 아닌 것을 얼마나 남길지 — 0 이면 사라지고 1 이면 그대로다.
 * 점은 제 색을 이만큼만 남기고 바탕색에 섞고, 이름표는 이 값을 불투명도로 쓴다
 */
export const DIM_FACTOR = 0.12

/** 이름표는 큰 점부터 이만큼만 — 전부 띄우면 글자가 그래프를 덮는다. 빽빽할수록 적게 */
export const maxLabels = (count: number): number => (count <= 60 ? 60 : count <= 150 ? 30 : 16)

/**
 * 별 등급 색 — 이어진 수가 많을수록 밝고 크게 빛난다. 앱 밤 테마처럼 무채색에 Coral 하나다: 연결 적은 점은
 * 어두운 회색, 올라갈수록 Coral(밤 primary #ff7a5c)로 달궈져 흰빛까지 간다. 색상은 Coral 하나에 고정한다 —
 * 등급마다 색상을 돌리면 점 색이 중심이 아니라 종류로 읽힌다.
 * 구간 문턱은 레퍼런스(codebase-memory-mcp `src/ui/layout3d.c` 의 `stellar_color`)에서 옮겼다 —
 * 인용으로 받은 표라 원본과 직접 대조하지는 못했다(미검증). 색은 우리 것이다.
 */
const STELLAR: { upTo: number; color: string }[] = [
  { upTo: 1, color: '#6e6e6e' },
  { upTo: 3, color: '#8a807d' },
  { upTo: 5, color: '#a88a80' },
  { upTo: 8, color: '#c98672' },
  { upTo: 12, color: '#e98266' },
  { upTo: 18, color: '#ff7a5c' },
  { upTo: 25, color: '#ff9478' },
  { upTo: 35, color: '#ffb7a3' },
  { upTo: 50, color: '#ffdcd2' }
]
const WHITE_GIANT = '#ffffff'

/**
 * 낮 무대의 등급 색 — 밤 색을 어둡게 당기는 것으로는 안 된다. 밤 팔레트는 위로 갈수록
 * 흰색에 가까워지는데(흰 별이 가장 세다), 흰 바탕에서는 그 위쪽 네 등급이 한 색으로 뭉친다.
 * 그래서 낮은 앱 테마처럼 무채색 바탕에 Coral 하나로 말한다 — 색상은 Coral(11°)에 고정하고 채도와
 * 농도만 단조롭게 올린다: 옅은 회색(연결 1개 이하)에서 primary(#c6472a)·primary-ink 를 지나 짙은 Coral 까지.
 * 가장 옅은 칸도 흰 바탕 위 2:1 은 넘긴다 — 수천 점 보관함에서는 점이 몇 픽셀이라 그보다 옅으면 안 보인다. 색상을 등급마다 돌리면 점 색이 중심이 아니라 종류로
 * 읽히고, 무채색 덩이와 딴 색상 덩이를 붙이면 중간에 탁한 띠가 생긴다(2026-10-12). 구간 문턱은 밤과 같아
 * 같은 그래프가 같은 이야기를 한다.
 */
const STELLAR_DAY: { upTo: number; color: string }[] = [
  { upTo: 1, color: '#b3b3b3' },
  { upTo: 3, color: '#aea5a3' },
  { upTo: 5, color: '#ac9691' },
  { upTo: 8, color: '#b08278' },
  { upTo: 12, color: '#ba6f5e' },
  { upTo: 18, color: '#c6573f' },
  { upTo: 25, color: '#c6472a' },
  { upTo: 35, color: '#a7351b' },
  { upTo: Infinity, color: '#8b2913' }
]
const DAY_GIANT = '#6e200c'

const table = (stage: Stage): { steps: { upTo: number; color: string }[]; giant: string } =>
  stage === 'light'
    ? { steps: STELLAR_DAY, giant: DAY_GIANT }
    : { steps: STELLAR, giant: WHITE_GIANT }

export const stellarColor = (degree: number, stage: Stage = 'dark'): string => {
  const { steps, giant } = table(stage)
  return steps.find((step) => degree <= step.upTo)?.color ?? giant
}

/**
 * 범례 — 색만으로는 무엇인지 알 수 없다. 구간을 손으로 옮겨 적으면 색표와 갈라지므로
 * 같은 표에서 뽑는다. 화면에는 이 색들을 순서대로 이은 띠와 양끝·중간 라벨로 보인다.
 * 열린 끝(Infinity) 표는 거멈토막이 없어 닿는 색만 둔다 — 닿지 않는 색을 띠에 두면 거짓말이다.
 */
export const stellarScale = (stage: Stage = 'dark'): string[] => {
  const { steps, giant } = table(stage)
  const colors = steps.map((step) => step.color)
  return Number.isFinite(steps[steps.length - 1]!.upTo) ? [...colors, giant] : colors
}

/**
 * 범례 — 이 그래프에 실제로 있는 연결 수로 양끝·가운데를 적고, 띠는 그 범위의 등급 색만 보인다.
 * 고정 문턱(1개 이하 … 51개 이상)을 적으면 2쪽 보관함에도 "51개 이상 · 중간은 12개쯤" 이 떴다(2026-12-07).
 * `degrees` 는 점마다의 연결 수다(연결 없는 점은 0).
 */
export const stellarLegend = (
  degrees: number[],
  stage: Stage = 'dark'
): { least: string; most: string; mid: string; colors: string[] } => {
  const sorted = [...degrees].sort((a, b) => a - b)
  const least = sorted[0] ?? 0
  const most = sorted[sorted.length - 1] ?? 0
  const mid = sorted[Math.floor((sorted.length - 1) / 2)] ?? 0
  const scale = stellarScale(stage)
  const from = scale.indexOf(stellarColor(least, stage))
  const to = scale.indexOf(stellarColor(most, stage))
  const { links, linksAbout } = getT().library
  return {
    least: links(least),
    most: links(most),
    mid: linksAbout(mid),
    colors: scale.slice(from, to + 1)
  }
}

/**
 * 점을 얼마나 더 밝게 태울지 — 붉은 기가 셀수록 더.
 * 번짐(bloom)은 밝기 문턱을 넘은 곳만 먹는다. 흰 점은 제 밝기로 이미 문턱을 넘지만
 * 불씨·Coral 색 점은 그대로면 못 넘어 저 혼자 안 빛난다 — 붉은 만큼 밀어 올린다.
 * (레퍼런스 density.ts nodeGlowBoost 의 red 항 0.9 — 우리 점은 화면에서 훨씬 크게 잡혀
 * 그 값이면 전부 타 버려 낮췄다)
 */
const GLOW = { base: 0.95, red: 0.5 }

export const glowBoost = (r: number, g: number, b: number): number =>
  GLOW.base + Math.max(0, r - Math.max(g, b)) * GLOW.red

/** 점마다 몇 개와 이어져 있나 — 별 등급과 크기가 이 수로 정해진다 */
export const degreeByKey = (graph: WikiGraph): Map<string, number> => {
  const degrees = new Map<string, number>()
  const bump = (key: string): void => {
    degrees.set(key, (degrees.get(key) ?? 0) + 1)
  }
  for (const edge of graph.edges) {
    bump(edge.source)
    bump(edge.target)
  }
  return degrees
}

/**
 * 3D 점의 반지름 — 종류가 기본 크기를 주고(nodeLook), 많이 이어진 점이 더 커진다.
 * 더해지는 양: 5개까지는 0, 그 위로는 이어진 수의 0.3배를 10 까지만 센다.
 * 5개→0, 6개→1.8 로 한 번 튀는 것까지 레퍼런스를 따랐다 — 다만 원본(`layout3d.c`)은
 * 인용으로 받은 것이고 이 기계에 소스가 없어 직접 대조하지 못했다(미검증).
 * 낮에는 거멈토막(50 초과)이 3할 더 커진다 — 진한 주황이 껍질에 고르게 흩어지면
 * 강조점이 없어 허브가 묻힌다. 밤은 손대지 않는다.
 */
export const node3DRadius = (node: GraphNode, degree: number, stage: Stage = 'dark'): number => {
  const boost = degree > 5 ? Math.min(degree * 0.3, 10) : 0
  // 레퍼런스는 자리 계산을 서버에서 해 점 사이가 훨씬 넓다 — 우리 배치의 점 간격에
  // 맞춘 비율이다. 더 키우면 점끼리 번짐이 겹쳐 덩어리로 보인다
  const radius = (nodeLook(node).size + boost) * 0.45
  return stage === 'light' && degree > 50 ? radius * 1.3 : radius
}
