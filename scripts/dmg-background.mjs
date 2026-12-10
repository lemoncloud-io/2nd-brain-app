#!/usr/bin/env node
// macOS 설치 창(DMG) 배경 — 위쪽 하늘에 랜딩 첫 화면의 예시 위키 파티클(어두운 바탕에 빛을 더한 점),
// 아래 종이색 바닥에 Doki 아이콘 → Applications 자리와 끌기 화살표, 맨 위에 한 줄 안내.
// 크기·아이콘 자리는 src-tauri/tauri.conf.json bundle.macOS.dmg 에서 읽는다 — 자리를 옮기면 이 스크립트를 다시 돌린다
// (그림 크기와 창 크기가 같은지는 src-tauri/tests/release_config.rs 가 본다).
// 사용: node scripts/dmg-background.mjs → src-tauri/dmg/background.tiff(1x·2x 두 장을 묶은 것)
// Finder 는 레티나에서 TIFF 의 2x 판을 쓴다 — PNG 한 장이면 글자가 번진다. tiffutil 이 필요해 mac 에서만 돈다.
// Finder 는 아이콘 이름을 바탕과 상관없이 검은 글자로 그린다 — 그래서 위는 어두운 하늘에 파티클, 아이콘이 서는 아래는 종이색 바닥이다.
// ui-hangul-ignore: 설치 창 그림 문구(설치 창은 앱 사전 밖이라 한국어·영어를 같이 그린다)
import { execFileSync } from 'node:child_process'
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { chromium } from '@playwright/test'

// 크기·아이콘 자리의 정본은 tauri.conf.json bundle.macOS.dmg — 그 값을 읽어 그린다(아이콘 가운데 좌표)
const dmg = JSON.parse(await readFile('src-tauri/tauri.conf.json', 'utf8')).bundle.macOS.dmg
const { width: WIDTH, height: HEIGHT } = dmg.windowSize
const APP_X = dmg.appPosition.x
const APPS_X = dmg.applicationFolderPosition.x
const ICON_Y = dmg.appPosition.y
const OUT = 'src-tauri/dmg'
const GROUND = '#0c0b0a'

// 앱과 같은 글꼴(Pretendard)을 그림에 싣는다 — 설치된 글꼴에 기대지 않는다
const font = (
  await readFile('node_modules/pretendard/dist/web/variable/woff2/PretendardVariable.woff2')
).toString('base64')

// 예시 위키: 7 주제 320 쪽이 이어진 점 구름. doki-landing-front src/field.js 의 wiki 모양·셰이더를 같은 씨앗으로 옮겼다
// (랜딩 81bc1ea 기준 — 랜딩 첫 화면과 같은 위키다). 브라우저 안에서 돈다.
function drawField(o) {
  const N = 26000
  const TAU = Math.PI * 2
  let seed = 20261111
  const rnd = () => {
    seed = (seed + 0x6d2b79f5) | 0
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
  const gauss = () => Math.sqrt(-2 * Math.log(1 - rnd())) * Math.cos(TAU * rnd())
  const hex = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16) / 255)
  const COLORS = ['#FF6B4A', '#FFC43D', '#35C9C2', '#FF9A3D', '#9CCB6B', '#8FC8FF', '#F6EFE2']
  const TOPIC = COLORS.map(hex)
  const PAPER = TOPIC[6]
  const PAGES = [52, 46, 64, 40, 58, 34, 26]
  const lerp3 = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t)
  const pick = (list) => list[Math.floor(rnd() * list.length)]
  const centres = PAGES.map((_, k) => {
    const y = 1 - (2 * (k + 0.5)) / PAGES.length
    const r = Math.sqrt(1 - y * y)
    const a = k * 2.399963
    return [Math.cos(a) * r * 0.82, y * 0.7, Math.sin(a) * r * 0.82]
  })
  const nodes = []
  const links = []
  PAGES.forEach((count, k) => {
    const first = nodes.length
    for (let j = 0; j < count; j++) {
      const spread = 0.085 + 0.2 * Math.sqrt(j / count)
      const at = centres[k].map((c) => c + gauss() * spread)
      const id = nodes.length
      let near = -1
      let best = Infinity
      for (let n = first; n < id; n++) {
        const d = nodes[n].at.reduce((s, v, i) => s + (v - at[i]) ** 2, 0)
        if (d < best) [best, near] = [d, n]
      }
      nodes.push({ at, k, deg: 0 })
      if (near >= 0) links.push([near, id])
      if (near >= 0 && rnd() < 0.3) links.push([first + Math.floor(rnd() * (id - first)), id])
    }
  })
  const bridges = []
  while (bridges.length < 56) {
    const a = Math.floor(rnd() * nodes.length)
    const b = Math.floor(rnd() * nodes.length)
    if (nodes[a].k !== nodes[b].k) bridges.push([a, b])
  }
  links.push(...bridges)
  for (const [a, b] of links) {
    nodes[a].deg++
    nodes[b].deg++
  }
  const weighted = nodes.flatMap((n, i) => Array(1 + Math.min(n.deg, 5)).fill(i))
  const pos = new Float32Array(N * 3)
  const col = new Float32Array(N * 3)
  for (let i = 0; i < N; i++) {
    const u = i / N
    let p
    let c
    let gain
    if (u < 0.4) {
      const n = nodes[pick(weighted)]
      const r = 0.007 + 0.004 * Math.min(n.deg, 5)
      ;[p, c, gain] = [n.at.map((v) => v + gauss() * r), TOPIC[n.k], 0.95]
    } else if (u < 0.9) {
      const [a, b] = pick(u < 0.74 ? links : bridges)
      const t = rnd()
      p = lerp3(nodes[a].at, nodes[b].at, t).map((v) => v + gauss() * 0.0025)
      ;[c, gain] = [lerp3(TOPIC[nodes[a].k], TOPIC[nodes[b].k], t), 0.42]
    } else {
      const r = 0.9 + rnd() * 0.75
      const a = rnd() * TAU
      const y = rnd() * 2 - 1
      const s = Math.sqrt(1 - y * y)
      ;[p, c, gain] = [[Math.cos(a) * s * r, y * r, Math.sin(a) * s * r], PAPER, 0.2]
    }
    pos.set(p, i * 3)
    col.set(
      c.map((v) => v * gain),
      i * 3
    )
  }
  const seeds = Float32Array.from({ length: N * 4 }, rnd)

  // 랜딩 field.js 의 셰이더(어두운 테마 경로만): 둥근 점, 깊이로 밝기, 빛을 더한다
  const VERT = `#version 300 es
  in vec3 aPos; in vec3 aCol; in vec4 aSeed;
  uniform float uScale, uPx, uAspect; uniform mat3 uRot; uniform vec2 uOffset;
  out vec3 vCol; out float vA;
  void main() {
    vec3 p = uRot * aPos;
    float w = 1.0 / (3.2 - p.z);
    vec2 s = p.xy * uScale * w * 2.4;
    s.x /= uAspect;
    gl_Position = vec4(s + uOffset, 0.0, 1.0);
    gl_PointSize = (1.3 + aSeed.z * 2.3) * uPx * w * 3.2;
    vCol = aCol;
    vA = 0.5 + 0.5 * smoothstep(-1.3, 0.9, p.z);
  }`
  const FRAG = `#version 300 es
  precision mediump float;
  in vec3 vCol; in float vA; out vec4 o;
  void main() {
    vec2 c = gl_PointCoord - 0.5;
    float a = smoothstep(1.0, 0.0, dot(c, c) * 4.0);
    a *= a * vA;
    o = vec4(vCol * a, 1.0);
  }`
  const canvas = document.querySelector('canvas')
  canvas.width = o.width * devicePixelRatio
  canvas.height = o.height * devicePixelRatio
  const gl = canvas.getContext('webgl2', { alpha: false, antialias: false })
  const program = gl.createProgram()
  for (const [type, source] of [
    [gl.VERTEX_SHADER, VERT],
    [gl.FRAGMENT_SHADER, FRAG]
  ]) {
    const shader = gl.createShader(type)
    gl.shaderSource(shader, source)
    gl.compileShader(shader)
    gl.attachShader(program, shader)
  }
  gl.linkProgram(program)
  if (!gl.getProgramParameter(program, gl.LINK_STATUS))
    throw new Error(gl.getProgramInfoLog(program))
  gl.useProgram(program)
  for (const [name, data, size] of [
    ['aPos', pos, 3],
    ['aCol', col, 3],
    ['aSeed', seeds, 4]
  ]) {
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer())
    gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW)
    const at = gl.getAttribLocation(program, name)
    gl.enableVertexAttribArray(at)
    gl.vertexAttribPointer(at, size, gl.FLOAT, false, 0, 0)
  }
  // 랜딩 hero 장면처럼 비스듬히(yaw 0.3, pitch 0.2), 안내 글 아래 하늘에 띄운다
  const [cy, sy, cp, sp] = [Math.cos(0.3), Math.sin(0.3), Math.cos(0.2), Math.sin(0.2)]
  const rot = [cy, sy * sp, -sy * cp, 0, cp, sp, sy, -cy * sp, cy * cp]
  const aspect = o.width / o.height
  const [scale, ox, oy] = [0.85, 0, 0.3]
  const U = (name) => gl.getUniformLocation(program, name)
  gl.uniform1f(U('uScale'), scale)
  gl.uniform1f(U('uPx'), devicePixelRatio)
  gl.uniform1f(U('uAspect'), aspect)
  gl.uniformMatrix3fv(U('uRot'), false, rot)
  gl.uniform2f(U('uOffset'), ox, oy)
  gl.enable(gl.BLEND)
  gl.blendFunc(gl.ONE, gl.ONE)
  gl.clearColor(...hex(o.ground), 1)
  gl.clear(gl.COLOR_BUFFER_BIT)
  gl.drawArrays(gl.POINTS, 0, N)
}

// 화살표는 로고 맨 앞 장 Coral 을 한 단 짙게 — 밝은 바닥 위에서 보이게. 아이콘 사이를 호로 잇는다
const x1 = APP_X + 82
const x2 = APPS_X - 90
const mid = (x1 + x2) / 2
const LIFT = 32
const AY = ICON_Y + 2
const headAngle = (Math.atan2(LIFT, x2 - mid) * 180) / Math.PI
const field = { width: WIDTH, height: HEIGHT, ground: GROUND }

const html = `<!doctype html>
<html><head><meta charset="utf-8"><style>
  @font-face { font-family: Pretendard; src: url(data:font/woff2;base64,${font}) format('woff2'); font-weight: 100 900; }
  html, body { margin: 0; width: ${WIDTH}px; height: ${HEIGHT}px; }
  body { position: relative; overflow: hidden; background: ${GROUND}; color: #f6efe2; font-family: Pretendard, -apple-system, sans-serif; }
  /* 파티클은 위쪽 하늘에만 — 아이콘 줄에 닿기 전에 사라진다 */
  canvas { position: absolute; inset: 0; width: ${WIDTH}px; height: ${HEIGHT}px;
    -webkit-mask-image: linear-gradient(rgba(0, 0, 0, 0.5) 0, #000 90px, #000 ${ICON_Y - 45}px, transparent ${ICON_Y + 25}px); }
  .veil { position: absolute; inset: 0; background: radial-gradient(230px 46px at 50% 70px, ${GROUND}e6 45%, transparent); }
  /* 아이콘·이름이 서는 종이색 바닥 — 앱 아이콘의 종이 색 */
  .floor { position: absolute; inset: 0;
    background: radial-gradient(ellipse 95% 64% at 50% 100%, #f6efe2 0%, #f3ebdd 54%, #f3ebdd99 68%, ${GROUND}00 84%); }
  .title { position: absolute; left: 0; right: 0; top: 44px; text-align: center; }
  .ko { margin: 0; font-size: 21px; font-weight: 650; letter-spacing: -0.025em; }
  .en { margin: 7px 0 0; font-size: 12.5px; font-weight: 450; color: rgba(246, 239, 226, 0.6); }
  .arrow { position: absolute; left: 0; top: 0; }
</style></head><body>
  <canvas></canvas>
  <div class="veil"></div>
  <div class="floor"></div>
  <div class="title">
    <p class="ko">Doki를 Applications 폴더로 끌어 놓으세요</p>
    <p class="en">Drag Doki into your Applications folder</p>
  </div>
  <svg class="arrow" width="${WIDTH}" height="${HEIGHT}" fill="none" stroke="#D9472A" stroke-width="3.6" stroke-linecap="round" stroke-linejoin="round">
    <path d="M${x1} ${AY} Q${mid} ${AY - LIFT} ${x2} ${AY}" />
    <path d="M-11 -8 L0 0 L-11 8" transform="translate(${x2} ${AY}) rotate(${headAngle})" />
  </svg>
  <script>(${drawField})(${JSON.stringify(field)})</script>
</body></html>`

// 1x·2x 를 임시 폴더에 그려 TIFF 하나로 묶는다 — 레포에는 TIFF 만 둔다
const work = await mkdtemp(join(tmpdir(), 'doki-dmg-'))
const shots = [join(work, 'background.png'), join(work, 'background@2x.png')]
const browser = await chromium.launch({ channel: 'chrome' })
try {
  for (const [i, path] of shots.entries()) {
    const page = await browser.newPage({
      viewport: { width: WIDTH, height: HEIGHT },
      deviceScaleFactor: i + 1
    })
    const errors = []
    page.on('pageerror', (error) => errors.push(error))
    await page.setContent(html)
    await page.evaluate(() => document.fonts.ready)
    if (errors.length) throw errors[0]
    await writeFile(path, await page.screenshot())
    await page.close()
  }
  await mkdir(OUT, { recursive: true })
  execFileSync('tiffutil', ['-cathidpicheck', ...shots, '-out', `${OUT}/background.tiff`])
} finally {
  await browser.close()
  await rm(work, { recursive: true, force: true })
}
console.log(`${OUT}/background.tiff ${WIDTH}x${HEIGHT} (1x + 2x)`)
