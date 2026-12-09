// 개발 빌드 전용 3D 그래프 성능 탐침 — `VITE_DOKI_GRAPH_PERF=1 pnpm dev` 일 때만 main.tsx 가 동적으로 불러온다.
// 배포 묶음에는 없다(import.meta.env.DEV 가 거짓이면 import 자체가 빠진다). 실제 Tauri 창에서 그래프 탭을 열고
// 평소(자동 회전)·드래그 회전·성장 재생을 재고, 결과를 vite dev 서버(vite.web.config.ts 의 받는 곳)로 보낸다.
// 한 번 재면 창을 다시 읽어 같은 순서로 다시 잰다 — 횟수는 VITE_DOKI_GRAPH_PERF_RUNS(기본 3).
// VITE_DOKI_GRAPH_PERF=shots 면 낮·밤 무대에서 평소·호버·성장 중반 화면을 찍어 보낸다.
import type { WebGLRenderer, Scene, Camera, Object3D } from 'three'
import { useWorkbench } from '../store/workbench'

/** graph-canvas-3d 가 DEV 에서만 내보내는 손잡이 */
export type GraphProbeHandle = {
  renderer: () => WebGLRenderer
  scene: () => Scene
  camera: () => Camera
  controls: () => unknown
  postProcessingComposer: () => { render: () => void }
  container: HTMLElement
  mountedAt: number
}

/** 캔버스가 손잡이를 알리는 창 이벤트 이름 */
export const PROBE_EVENT = 'doki-graph-canvas'

const SINK = '/__doki-graph-perf'
const KEY = 'doki-graph-perf-tally'

type Frame = {
  interval: number
  work: number
  calls: number
  triangles: number
  sceneCalls: number
}
type SceneResult = {
  frames: number
  interval: Stats
  work: Stats
  calls: Stats
  sceneCalls: Stats
  triangles: Stats
  drawn: Record<string, number>
}
type Stats = { median: number; p95: number; max: number }

const stats = (values: number[]): Stats => {
  const sorted = [...values].sort((a, b) => a - b)
  const at = (q: number): number =>
    sorted.length === 0 ? 0 : sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))]!
  return { median: at(0.5), p95: at(0.95), max: sorted[sorted.length - 1] ?? 0 }
}

const sleep = (ms: number): Promise<void> => new Promise((done) => setTimeout(done, ms))
const nextFrame = (): Promise<number> => new Promise((done) => requestAnimationFrame(done))

const send = async (body: Record<string, unknown>): Promise<void> => {
  await fetch(SINK, { method: 'POST', body: JSON.stringify(body) })
}

// rAF 콜백마다 걸린 시간을 더한다 — 라이브러리 루프·소품 루프·재생 루프가 다 rAF 위에서 돈다
let workAcc = 0
const installWorkMeter = (): void => {
  const raf = window.requestAnimationFrame.bind(window)
  window.requestAnimationFrame = (callback: FrameRequestCallback): number =>
    raf((time) => {
      const start = performance.now()
      try {
        callback(time)
      } finally {
        workAcc += performance.now() - start
      }
    })
}

/** 점·선을 그리는 물체인가 — 라이브러리가 만든 점·선(조상에 __graphObjType)이거나 직접 그린 graph-* */
const isGraphObject = (object: Object3D): boolean => {
  if (object.name.startsWith('graph-')) return true
  for (let o: Object3D | null = object; o; o = o.parent)
    if (Object.prototype.hasOwnProperty.call(o, '__graphObjType')) return true
  return false
}

/**
 * 장면 안에서 지금 그려지는 물체 수를 종류별로 — 0 층(보이는 층)에 있고 visible 인 것만. graph 는 점·선을 그리는
 * 물체 중 이름표(Sprite)가 아니고 실제로 그릴 것이 있는 것(선 묶음 drawRange 0 은 그리기 호출이 없다)
 */
const drawnObjects = (scene: Scene): Record<string, number> => {
  const out: Record<string, number> = { graph: 0 }
  scene.traverseVisible((object: Object3D) => {
    if (!object.layers.isEnabled(0)) return
    const type = (object as { isInstancedMesh?: boolean }).isInstancedMesh
      ? 'InstancedMesh'
      : object.type
    if (type === 'Group' || type === 'Object3D' || type === 'Scene') return
    out[type] = (out[type] ?? 0) + 1
    const range = (object as { geometry?: { drawRange?: { count: number } } }).geometry?.drawRange
    if (type !== 'Sprite' && isGraphObject(object) && range?.count !== 0) out['graph']! += 1
  })
  return out
}

let sceneCallsAcc = 0
const metered = new WeakSet<WebGLRenderer>()
const meterScene = (handle: GraphProbeHandle): void => {
  const renderer = handle.renderer()
  if (metered.has(renderer)) return
  metered.add(renderer)
  const graphScene = handle.scene()
  renderer.info.autoReset = false
  const render = renderer.render.bind(renderer)
  renderer.render = (scene: Object3D, camera: Camera): void => {
    const before = renderer.info.render.calls
    render(scene, camera)
    if (scene === graphScene) sceneCallsAcc += renderer.info.render.calls - before
  }
}

/** ms 동안 프레임마다 간격·rAF 일·그리기 호출을 적는다. during 은 프레임마다 부른다(드래그 손짓) */
const sample = async (
  handle: GraphProbeHandle,
  ms: number,
  during?: (elapsed: number) => void
): Promise<SceneResult> => {
  const renderer = handle.renderer()
  const frames: Frame[] = []
  await nextFrame()
  renderer.info.reset()
  workAcc = 0
  sceneCallsAcc = 0
  let last = performance.now()
  const started = last
  for (;;) {
    const now = await nextFrame()
    const frame: Frame = {
      interval: now - last,
      work: workAcc,
      calls: renderer.info.render.calls,
      triangles: renderer.info.render.triangles,
      sceneCalls: sceneCallsAcc
    }
    frames.push(frame)
    renderer.info.reset()
    workAcc = 0
    sceneCallsAcc = 0
    last = now
    if (now - started >= ms) break
    during?.(now - started)
  }
  const pick = (key: keyof Frame): Stats => stats(frames.map((f) => f[key]))
  return {
    frames: frames.length,
    interval: pick('interval'),
    work: pick('work'),
    calls: pick('calls'),
    sceneCalls: pick('sceneCalls'),
    triangles: pick('triangles'),
    drawn: drawnObjects(handle.scene())
  }
}

const pointer = (
  target: EventTarget,
  type: string,
  x: number,
  y: number,
  buttons: number
): void => {
  target.dispatchEvent(
    new PointerEvent(type, {
      bubbles: true,
      cancelable: true,
      clientX: x,
      clientY: y,
      pageX: x,
      pageY: y,
      pointerId: 1,
      pointerType: 'mouse',
      isPrimary: true,
      button: 0,
      buttons
    } as PointerEventInit)
  )
}

/** 캔버스 가운데를 잡고 오른쪽으로 끈다 — OrbitControls 는 잡은 포인터를 붙잡으려 해서 가짜 포인터에는 막아 둔다 */
const drag = async (handle: GraphProbeHandle, ms: number): Promise<SceneResult> => {
  const canvas = handle.renderer().domElement
  canvas.setPointerCapture = (): void => {}
  canvas.releasePointerCapture = (): void => {}
  const rect = canvas.getBoundingClientRect()
  let x = rect.left + rect.width * 0.4
  const y = rect.top + rect.height * 0.5
  pointer(canvas, 'pointerdown', x, y, 1)
  const result = await sample(handle, ms, () => {
    x += 4
    if (x > rect.left + rect.width * 0.9) x = rect.left + rect.width * 0.1
    pointer(canvas, 'pointermove', x, y, 1)
  })
  pointer(canvas, 'pointerup', x, y, 0)
  return result
}

const waitFor = async (test: () => boolean, ms: number, what: string): Promise<void> => {
  const until = performance.now() + ms
  while (!test()) {
    if (performance.now() > until) throw new Error(`graph probe: timed out waiting for ${what}`)
    await sleep(16)
  }
}

/** 잴 때 캔버스 칸 크기 — 창 크기·옆 칸과 무관하게 전후가 같은 크기를 잰다 */
const PIN = { width: 960, height: 600 }

// 칸이 생기는 순간 크기를 고정한다 — 캔버스가 크기를 재기 전에. 뜬 뒤에 크기가 바뀌면 그래프가 처음부터
// 다시 맞추고(엔진 멎음 표시가 풀려) 재생이 안 켜진다
new MutationObserver(() => {
  const container = document.querySelector<HTMLElement>('[data-testid="graph-canvas"]')
  if (!container || container.dataset['pinned']) return
  container.dataset['pinned'] = '1'
  Object.assign(container.style, {
    position: 'fixed',
    left: '0px',
    top: '0px',
    width: `${PIN.width}px`,
    height: `${PIN.height}px`,
    flex: 'none',
    zIndex: '50'
  })
}).observe(document.documentElement, { childList: true, subtree: true })

let handle: GraphProbeHandle | null = null
window.addEventListener(PROBE_EVENT, (event) => {
  handle = (event as CustomEvent<GraphProbeHandle>).detail
  meterScene(handle)
})

const openGraph = async (): Promise<{
  handle: GraphProbeHandle
  firstShow: number
  mount: number
}> => {
  const started = performance.now()
  useWorkbench.getState().openKnowledge('graph')
  await waitFor(() => handle !== null, 180000, 'canvas')
  const h = handle!
  await waitFor(() => h.container.dataset['settled'] === '1', 180000, 'settled')
  // 멎은 뒤 자리가 물체에 옮겨지고 한 프레임 그려져야 점이 다 놓인 것이다
  await nextFrame()
  await nextFrame()
  return { handle: h, firstShow: performance.now() - started, mount: h.mountedAt - started }
}

/** 성장 재생을 켜고 끈다 — 툴바 단추와 같은 단축키 D(graph-view) */
const toggleGrowth = (): void => {
  // 듣는 쪽은 document 지만 대상의 closest 를 부른다 — Document 에는 없어서 body 에서 띄운다
  document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'd', bubbles: true }))
}

const step = (name: string): void => {
  void send({
    file: 'progress.jsonl',
    line: { name, at: Math.round(performance.now()), hidden: document.hidden }
  })
}

const measure = async (): Promise<void> => {
  const label = String(import.meta.env['VITE_DOKI_GRAPH_PERF_LABEL'] ?? 'run')
  const runs = Number(import.meta.env['VITE_DOKI_GRAPH_PERF_RUNS'] ?? 3)
  // 회차 기록 — 첫 회는 예열(dev 의존성 최적화·디버그 Rust 의 첫 목록)이라 버리고, 창이 가려져
  // rAF 가 1초 넘게 멎은 회차도 버린다. 시도는 runs + 6 번까지
  const tally = JSON.parse(sessionStorage.getItem(KEY) ?? '{"attempt":0,"kept":0}') as {
    attempt: number
    kept: number
  }
  if (tally.kept >= runs || tally.attempt >= runs + 6) return
  const run = tally.kept
  // 보관함·사전이 다 뜬 뒤에 연다 — 첫 표시 시간에 앱 부팅이 섞이지 않게
  step(`attempt ${tally.attempt + 1} boot`)
  // 창이 안 보이면 rAF 가 멎는다 — 보일 때까지 기다린다
  while (document.hidden) await sleep(1000)
  await sleep(4000)
  const { handle: h, firstShow, mount } = await openGraph()
  step('settled')
  await sleep(2500)
  const idle = await sample(h, 6000)
  step('idle')
  // 아무것도 안 움직이는 화면 — 자동 회전을 끄고 카메라가 멎은 뒤 3초
  const controls = h.controls() as { autoRotate: boolean }
  controls.autoRotate = false
  await sleep(1500)
  const still = await sample(h, 3000)
  controls.autoRotate = true
  step('still')
  const dragging = await drag(h, 4000)
  step('drag')
  await sleep(1000)
  toggleGrowth()
  await waitFor(() => h.container.dataset['growth'] === 'playing', 5000, 'growth start')
  const growth = await sample(h, 15000)
  step('growth')
  await waitFor(() => h.container.dataset['growth'] !== 'playing', 20000, 'growth end')
  const renderer = h.renderer()
  const stalled = [idle, dragging, growth].some((scene) => scene.interval.max > 1000)
  const warmup = tally.attempt === 0
  await send({
    file: `${label}${warmup || stalled ? '-dropped' : ''}.jsonl`,
    line: {
      warmup,
      stalled,
      label,
      run: run + 1,
      at: new Date().toISOString(),
      nodes: Number(h.container.dataset['nodeCount'] ?? 0),
      size: { width: renderer.domElement.clientWidth, height: renderer.domElement.clientHeight },
      pixelRatio: renderer.getPixelRatio(),
      stage: document.documentElement.classList.contains('dark') ? 'dark' : 'light',
      firstShow,
      mount,
      listMs,
      idle,
      still,
      drag: dragging,
      growth
    }
  })
  const next = { attempt: tally.attempt + 1, kept: tally.kept + (warmup || stalled ? 0 : 1) }
  sessionStorage.setItem(KEY, JSON.stringify(next))
  if (next.kept < runs && next.attempt < runs + 6) location.reload()
  else await send({ file: `${label}.jsonl`, done: true })
}

const shot = async (h: GraphProbeHandle, name: string): Promise<void> => {
  // 그린 직후 같은 작업 안에서 읽어야 버퍼가 남아 있다
  h.postProcessingComposer().render()
  const data = h.renderer().domElement.toDataURL('image/png')
  await send({ file: `${name}.png`, png: data.slice(data.indexOf(',') + 1) })
}

const shots = async (): Promise<void> => {
  const label = String(import.meta.env['VITE_DOKI_GRAPH_PERF_LABEL'] ?? 'run')
  await sleep(4000)
  const { handle: h } = await openGraph()
  const controls = h.controls() as { autoRotate: boolean }
  const root = document.documentElement
  const wasDark = root.classList.contains('dark')
  for (const stage of ['dark', 'light'] as const) {
    root.classList.toggle('dark', stage === 'dark')
    await sleep(2500)
    controls.autoRotate = false
    await sleep(800)
    await shot(h, `${label}-${stage}-idle`)
    const [px, py] = (h.container.dataset['probe'] ?? '0,0').split(',').map(Number)
    const rect = h.container.getBoundingClientRect()
    pointer(h.renderer().domElement, 'pointermove', rect.left + px!, rect.top + py!, 0)
    await sleep(800)
    await shot(h, `${label}-${stage}-hover`)
    pointer(h.renderer().domElement, 'pointermove', rect.left + 2, rect.top + 2, 0)
    await sleep(500)
    toggleGrowth()
    await sleep(7500)
    await shot(h, `${label}-${stage}-growth`)
    await waitFor(() => h.container.dataset['growth'] !== 'playing', 20000, 'growth end')
  }
  root.classList.toggle('dark', wasDark)
  await send({ file: `${label}-shots.jsonl`, done: true })
}

// 그래프 목록 IPC 에 걸린 시간 — 첫 표시 중 렌더러 밖(Rust) 몫을 가른다
let listMs = 0
const api = (window as unknown as { api: Record<string, (...a: unknown[]) => Promise<unknown>> })
  .api
const list = api['listGraphPages']!.bind(api)
api['listGraphPages'] = async (...a: unknown[]): Promise<unknown> => {
  const started = performance.now()
  try {
    return await list(...a)
  } finally {
    listMs += performance.now() - started
  }
}

installWorkMeter()
void (import.meta.env['VITE_DOKI_GRAPH_PERF'] === 'shots' ? shots() : measure()).catch(
  (e: unknown) =>
    void send({
      file: 'error.jsonl',
      line: {
        error: String(e),
        canvas: handle !== null,
        data: handle ? { ...handle.container.dataset } : null,
        view: useWorkbench.getState().view
      }
    })
)
