#!/usr/bin/env node
// Doki 브랜드 키트(docs/brand) 생성 — 심볼·워드마크·락업 SVG 와 심볼 PNG.
// 심볼은 랜딩·앱 로고(src/renderer/src/lib/logo.ts, 랜딩 index.html #i-mark)와 같은 그림이고,
// 워드마크는 랜딩 헤더처럼 Pretendard Variable 760, 자간 -0.04em 을 harfbuzz 로 조판해 윤곽선으로 바꾼다.
// 필요: python3 에 fonttools·uharfbuzz(python3 -m venv /tmp/ft && /tmp/ft/bin/pip install fonttools uharfbuzz),
//       PNG 는 설치된 Google Chrome(Playwright channel 'chrome').
// 사용: BRAND_PYTHON=/tmp/ft/bin/python node scripts/brand-kit.mjs
import { execFileSync } from 'node:child_process'
import { mkdir, writeFile } from 'node:fs/promises'
import { chromium } from '@playwright/test'

const OUT = 'docs/brand'
const FONT = 'node_modules/pretendard/dist/public/variable/PretendardVariable.ttf'
const WEIGHT = 760
const TRACKING = -0.04
const PAPER = '#F6EFE2'
const INK = '#161716'

// 로고 좌표(lib/logo.ts 와 같다) — 184 단위 정사각 안에 120 단위 장 셋이 32 씩 비켜 겹친다
const SHEETS = [
  { at: 0, color: '#FF6B4A', opacity: 1 },
  { at: 32, color: '#FFC43D', opacity: 0.92 },
  { at: 64, color: '#2BA5A0', opacity: 0.92 }
]
const SIZE = 120
const CORNER = 30
const SPAN = 184

const SHAPE = String.raw`
import json, sys
import uharfbuzz as hb
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
path, text, weight, tracking = sys.argv[1], sys.argv[2], float(sys.argv[3]), float(sys.argv[4])
blob = hb.Blob.from_file_path(path)
font = hb.Font(hb.Face(blob))
font.set_variations({"wght": weight})
buf = hb.Buffer(); buf.add_str(text); buf.guess_segment_properties()
hb.shape(font, buf, {"kern": True, "liga": True})
tt = instantiateVariableFont(TTFont(path), {"wght": weight})
gs = tt.getGlyphSet(); order = tt.getGlyphOrder(); upm = tt["head"].unitsPerEm
x = 0.0; parts = []
for i, (info, pos) in enumerate(zip(buf.glyph_infos, buf.glyph_positions)):
    pen = SVGPathPen(gs)
    gs[order[info.codepoint]].draw(TransformPen(pen, (1, 0, 0, -1, x + pos.x_offset, -pos.y_offset)))
    parts.append(pen.getCommands())
    x += pos.x_advance + (tracking * upm if i < len(buf.glyph_infos) - 1 else 0)
print(json.dumps({"d": " ".join(parts), "width": x, "upm": upm, "cap": tt["OS/2"].sCapHeight}))
`

const shape = (text) =>
  JSON.parse(
    execFileSync(
      process.env.BRAND_PYTHON ?? 'python3',
      ['-I', '-c', SHAPE, FONT, text, String(WEIGHT), String(TRACKING)],
      {
        encoding: 'utf8'
      }
    )
  )

const n = (v) => Math.round(v * 100) / 100

/** 색 로고 — 뒤 두 장은 .92 불투명이라 겹친 자리가 비친다(랜딩 #i-mark) */
const colorMark = (x, y, s) =>
  SHEETS.map(
    (sh) =>
      `<rect x="${n(x + sh.at * s)}" y="${n(y + sh.at * s)}" width="${n(SIZE * s)}" height="${n(SIZE * s)}" rx="${n(CORNER * s)}" fill="${sh.color}"${sh.opacity < 1 ? ` fill-opacity="${sh.opacity}"` : ''}/>`
  ).join('')

/** 단색 로고 — 한 색이면 겹친 자리가 뭉치므로 앞 장 둘레를 GAP 만큼 파내 장을 가른다(바탕이 비쳐 어느 바탕에도 쓴다) */
const GAP = 8
const monoMark = (color) => {
  const masks = SHEETS.slice(0, -1)
    .map((sh, i) => {
      const cuts = SHEETS.slice(i + 1)
        .map(
          (f) =>
            `<rect x="${f.at - GAP}" y="${f.at - GAP}" width="${SIZE + 2 * GAP}" height="${SIZE + 2 * GAP}" rx="${CORNER + GAP}" fill="#000"/>`
        )
        .join('')
      return `<mask id="m${i}" maskUnits="userSpaceOnUse" x="0" y="0" width="${SPAN}" height="${SPAN}"><rect width="${SPAN}" height="${SPAN}" fill="#fff"/>${cuts}</mask>`
    })
    .join('')
  const rects = SHEETS.map(
    (sh, i) =>
      `<rect x="${sh.at}" y="${sh.at}" width="${SIZE}" height="${SIZE}" rx="${CORNER}" fill="${color}"${i < SHEETS.length - 1 ? ` mask="url(#m${i})"` : ''}/>`
  ).join('')
  return `<defs>${masks}</defs>${rects}`
}

const svg = (w, h, body, title) =>
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${n(w)} ${n(h)}" width="${n(w)}" height="${n(h)}" role="img" aria-label="${title}"><title>${title}</title>${body}</svg>\n`

const word = shape('Doki')
/** 워드마크 path 를 글자 크기 fs, 기준선 (x, base) 에 놓는다 */
const wordAt = (x, base, fs, color) =>
  `<path transform="translate(${n(x)} ${n(base)}) scale(${fs / word.upm})" fill="${color}" d="${word.d}"/>`

const files = new Map()
// 심볼
files.set('symbol/doki-symbol.svg', svg(SPAN, SPAN, colorMark(0, 0, 1), 'Doki'))
files.set('symbol/doki-symbol-black.svg', svg(SPAN, SPAN, monoMark('#000000'), 'Doki'))
files.set('symbol/doki-symbol-white.svg', svg(SPAN, SPAN, monoMark('#FFFFFF'), 'Doki'))
files.set(
  'symbol/doki-symbol-tile.svg',
  svg(
    256,
    256,
    `<rect width="256" height="256" rx="58" fill="${PAPER}"/>${colorMark(128 - SPAN * 0.35, 128 - SPAN * 0.35, 0.7)}`,
    'Doki'
  )
)

// 워드마크만 — 글자 크기 100 기준
{
  const fs = 100
  const s = fs / word.upm
  const top = word.cap * s
  files.set('lockups/doki-wordmark.svg', svg(word.width * s, top, wordAt(0, top, fs, INK), 'Doki'))
}

// 가로 락업 — 랜딩 헤더 비율(로고 26 · 간격 10 · 글자 20). 대문자 높이의 가운데를 로고 가운데에 맞춘다
const horizontal = (color) => {
  const fs = (SPAN * 20) / 26
  const s = fs / word.upm
  const x = SPAN + (SPAN * 10) / 26
  const base = SPAN / 2 + (word.cap * s) / 2
  return svg(x + word.width * s, SPAN, colorMark(0, 0, 1) + wordAt(x, base, fs, color), 'Doki')
}
files.set('lockups/doki-horizontal-light.svg', horizontal(INK))
files.set('lockups/doki-horizontal-dark.svg', horizontal(PAPER))

// 세로 락업 — 글자 크기는 로고의 절반, 로고와 대문자 사이는 로고의 1/4
const stacked = (color) => {
  const fs = SPAN / 2
  const s = fs / word.upm
  const w = Math.max(SPAN, word.width * s)
  const cap = word.cap * s
  const base = SPAN + SPAN / 4 + cap
  return svg(
    w,
    base,
    colorMark((w - SPAN) / 2, 0, 1) + wordAt((w - word.width * s) / 2, base, fs, color),
    'Doki'
  )
}
files.set('lockups/doki-stacked-light.svg', stacked(INK))
files.set('lockups/doki-stacked-dark.svg', stacked(PAPER))

for (const [rel, text] of files) {
  await mkdir(`${OUT}/${rel.split('/')[0]}`, { recursive: true })
  await writeFile(`${OUT}/${rel}`, text)
  console.log(`${OUT}/${rel}`)
}

// 심볼 PNG — 64·512, 투명 바탕(타일만 제 바탕)
const browser = await chromium.launch({ channel: 'chrome' })
try {
  const page = await browser.newPage()
  for (const name of [
    'doki-symbol',
    'doki-symbol-black',
    'doki-symbol-white',
    'doki-symbol-tile'
  ]) {
    for (const px of [64, 512]) {
      const text = files.get(`symbol/${name}.svg`)
      await page.setViewportSize({ width: px, height: px })
      await page.setContent(
        `<style>html,body{margin:0;background:transparent}svg{display:block;width:${px}px;height:${px}px}</style>${text}`
      )
      const out = `${OUT}/symbol/png/${name}-${px}.png`
      await mkdir(`${OUT}/symbol/png`, { recursive: true })
      await page.screenshot({ path: out, omitBackground: true })
      console.log(out)
    }
  }
} finally {
  await browser.close()
}
