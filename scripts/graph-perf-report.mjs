#!/usr/bin/env node
// 3D 그래프 성능 탐침(src/renderer/src/lib/graph-perf-probe.ts) 결과를 표로 — 회차마다 잰 값의 중앙값.
// node scripts/graph-perf-report.mjs [--dir /tmp/doki-graph-perf] [--before before] [--after after] [--check]
// --check: after 가 목표(그리기 호출·프레임 시간·첫 표시)에 닿았는지 — 못 닿으면 exit 1
import { existsSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'

const args = process.argv.slice(2)
const flag = (name, fallback) => {
  const i = args.indexOf(name)
  return i >= 0 ? args[i + 1] : fallback
}
const dir = flag('--dir', process.env.DOKI_GRAPH_PERF_OUT ?? '/tmp/doki-graph-perf')
const labels = { before: flag('--before', 'before'), after: flag('--after', 'after') }
const check = args.includes('--check')

const median = (values) => {
  const sorted = values.filter((v) => typeof v === 'number').sort((a, b) => a - b)
  if (sorted.length === 0) return NaN
  const mid = Math.floor(sorted.length / 2)
  return sorted.length % 2 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2
}

const load = (label) => {
  const file = resolve(dir, label + '.jsonl')
  if (!existsSync(file)) return []
  return readFileSync(file, 'utf8')
    .trim()
    .split('\n')
    .filter(Boolean)
    .map((l) => JSON.parse(l))
    .slice(-3)
}

/** 점·선 그리기 호출 — 탐침이 점·선을 그리는 물체만 센 값(이름표·소품 제외) */
const graphCalls = (scene) => scene.drawn?.graph ?? NaN

const rows = [
  ['first show (ms)', (r) => r.firstShow],
  ['  graph list IPC (ms)', (r) => r.listMs ?? NaN],
  ['  open to canvas mount (ms)', (r) => r.mount],
  ['  mount to settled+drawn (ms)', (r) => r.firstShow - r.mount],
  ['idle frame median (ms)', (r) => r.idle.interval.median],
  ['idle frame p95 (ms)', (r) => r.idle.interval.p95],
  ['idle rAF work median (ms)', (r) => r.idle.work.median],
  ['idle draw calls (all passes)', (r) => r.idle.calls.median],
  ['idle draw calls (scene)', (r) => r.idle.sceneCalls.median],
  ['idle draw calls (points+links)', (r) => graphCalls(r.idle)],
  ['idle triangles', (r) => r.idle.triangles.median],
  ['still draw calls (scene, median frame)', (r) => r.still?.sceneCalls.median ?? NaN],
  ['still rAF work median (ms)', (r) => r.still?.work.median ?? NaN],
  ['drag frame median (ms)', (r) => r.drag.interval.median],
  ['drag frame p95 (ms)', (r) => r.drag.interval.p95],
  ['drag rAF work median (ms)', (r) => r.drag.work.median],
  ['growth frame median (ms)', (r) => r.growth.interval.median],
  ['growth frame p95 (ms)', (r) => r.growth.interval.p95],
  ['growth frame worst (ms)', (r) => r.growth.interval.max],
  ['growth rAF work median (ms)', (r) => r.growth.work.median]
]

const before = load(labels.before)
const after = load(labels.after)
const fmt = (v) => (Number.isNaN(v) ? '-' : Number.isInteger(v) ? String(v) : v.toFixed(1))
const meta = (runs) =>
  runs.length === 0
    ? 'none'
    : `${runs.length} runs · ${runs[0].nodes} nodes · ${runs[0].size.width}x${runs[0].size.height}@${runs[0].pixelRatio} · ${runs[0].stage}`
console.log(`before: ${meta(before)}`)
console.log(`after:  ${meta(after)}`)
console.log('')
console.log('| metric | before | after | ratio |')
console.log('|---|---|---|---|')
const value = {}
for (const [name, get] of rows) {
  const b = median(before.map(get))
  const a = median(after.map(get))
  value[name] = { b, a }
  const ratio = Number.isNaN(a) || Number.isNaN(b) || a === 0 ? '-' : `${(b / a).toFixed(1)}x`
  console.log(`| ${name} | ${fmt(b)} | ${fmt(a)} | ${ratio} |`)
}

if (check) {
  const fails = []
  if (before.length < 3 || after.length < 3) fails.push('need 3 runs each of before and after')
  else {
    if (value['idle draw calls (points+links)'].a > 10) fails.push('points+links draw calls > 10')
    for (const scene of ['idle', 'drag', 'growth']) {
      const { b, a } = value[`${scene} frame median (ms)`]
      if (!(a <= 16.6 || a <= b / 10)) fails.push(`${scene} frame median ${fmt(a)}ms`)
      if (value[`${scene} frame p95 (ms)`].a > 33) fails.push(`${scene} frame p95 > 33ms`)
    }
    const show = value['first show (ms)']
    if (!(show.a <= show.b / 5)) fails.push(`first show ${fmt(show.a)}ms > 1/5 of ${fmt(show.b)}ms`)
  }
  if (fails.length > 0) {
    console.error('\nFAIL: ' + fails.join('; '))
    process.exit(1)
  }
  console.log('\nPASS')
}
