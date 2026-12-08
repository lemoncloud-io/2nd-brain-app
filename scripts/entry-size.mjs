#!/usr/bin/env node
// 첫 화면이 받는 JS 의 크기 — dist-web/index.html 이 부르는 묶음과 그 묶음이 정적으로 이어 받는 묶음을 더해 상한과 견준다.
// 첫 화면에 안 쓰는 화면·라이브러리가 다시 첫 묶음에 들어오면 여기서 막힌다(쓸 때 받기 = components/lazy-part.tsx).
// 사용: pnpm build:web && node scripts/entry-size.mjs
// ui-hangul-ignore: 빌드 스크립트 주석
import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

/** 바이트. 줄이면 같이 낮추고, 올릴 때는 무엇이 첫 화면에 꼭 필요한지 PR 본문에 적는다(올린 이력은 PR 본문에 있다).
 * 눌러야 뜨는 것(메뉴 몸통·대화상자·화면)은 lazyPart 로 받아 이 상한 밖에 둔다 */
const LIMIT = 765_500

const dist = join(dirname(fileURLToPath(import.meta.url)), '..', 'dist-web')
const html = readFileSync(join(dist, 'index.html'), 'utf8')
const first = [...html.matchAll(/(?:src|href)="\.\/(assets\/[^"]+\.js)"/g)].map((m) => m[1])
if (first.length === 0) throw new Error('entry-size: index.html names no script')

const sizes = new Map()
const visit = (path) => {
  if (sizes.has(path)) return
  const code = readFileSync(join(dist, path), 'utf8')
  sizes.set(path, Buffer.byteLength(code))
  // 정적 import 만 — import("./x.js") 는 쓸 때 받는 것이다
  for (const m of code.matchAll(/(?:from|import)\s*"\.\/([^"]+\.js)"/g)) visit(`assets/${m[1]}`)
}
first.forEach(visit)

const total = [...sizes.values()].reduce((sum, n) => sum + n, 0)
for (const [path, n] of sizes) console.log(`${n} ${path}`)
console.log(`entry: ${total} B of ${LIMIT} B`)
if (total > LIMIT) process.exitCode = 1
