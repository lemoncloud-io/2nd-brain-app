#!/usr/bin/env node
// README 스크린샷 — 웹 e2e 가짜 백엔드의 데모 보관함(?demo=en|ko, e2e-web/app/demo-vault.ts)을 찍어 docs/media 에 PNG 로 둔다.
// 그림에는 데모 보관함만 나온다 — 실제 사용자 자료가 들어가지 않는다.
// 먼저 e2e 개발 서버를 띄운다: pnpm exec vite --config e2e-web/vite.config.ts
// 그래프 성장 재생은 영상으로 받아 애니메이션 WebP 로 만든다(ffmpeg·img2webp 가 PATH 에 있어야 한다 — brew install ffmpeg webp).
// 사용: node scripts/capture-readme-shots.mjs [서버 주소, 기본 http://localhost:5176] [이름 일부만 찍기]
import { execFileSync } from 'node:child_process'
import { mkdtemp, readdir, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { chromium } from '@playwright/test'

const base = process.argv[2] ?? 'http://localhost:5176'
const only = process.argv[3]
const VIEWPORT = { width: 1440, height: 900 }

const QUESTION = {
  en: 'How should I review what I read this week?',
  ko: '이번 주에 읽은 걸 어떻게 복습하면 좋을까?'
}
const QUERY = { en: 'memory', ko: '기억' }

/** 파일 트리에서 문서를 연다 — e2e-web/specs/helpers.ts openDoc 과 같은 길 */
const openDoc = async (page, rel) => {
  const parts = rel.split('/').slice(0, -1)
  for (let i = 1; i <= parts.length; i += 1) {
    const dir = page.getByTestId('tree-dir:' + parts.slice(0, i).join('/'))
    if ((await dir.getAttribute('aria-expanded')) !== 'true') await dir.click()
  }
  await page.getByTestId('tree-file:' + rel).click()
  await page.getByTestId('wiki-reader').waitFor()
}
const knowledge = async (page, section) => {
  await page.getByTestId('nav-knowledge').click()
  await page.getByTestId('knowledge-tab-' + section).click()
}
const ask = async (page, lang) => {
  await page.getByTestId('chat-tab-chat').click()
  await page.getByTestId('chat-input').fill(QUESTION[lang])
  await page.getByTestId('chat-ask').click()
  await page.getByTestId('chat-turn-elapsed').waitFor()
}

const SHOTS = [
  {
    name: 'doc-light',
    prep: async (p, lang) => {
      await openDoc(p, 'wiki/spaced-repetition.md')
      await ask(p, lang)
    }
  },
  {
    name: 'doc-dark',
    theme: 'dark',
    prep: async (p, lang) => {
      await openDoc(p, 'wiki/spaced-repetition.md')
      await ask(p, lang)
    }
  },
  {
    name: 'search',
    prep: async (p, lang) => {
      await knowledge(p, 'search')
      await p.getByTestId('search-input').fill(QUERY[lang])
      await p.getByTestId('search-hit:wiki/memory.md').waitFor()
    }
  },
  {
    name: 'graph',
    theme: 'dark',
    settle: 6000,
    prep: async (p) => {
      await knowledge(p, 'graph')
      await p.getByTestId('graph-view').waitFor()
    }
  },
  {
    name: 'review',
    prep: async (p) => {
      await knowledge(p, 'review')
      await p.getByTestId('review-approve-wiki/memory-consolidation.md').waitFor()
    }
  }
]

const browser = await chromium.launch({
  channel: 'chrome',
  args: ['--use-angle=metal', '--enable-gpu']
})
/** 창 첫 페인트 값을 심고 데모 보관함을 연다 — Tauri 판은 Rust 가 심는다(src-tauri state.rs boot_script) */
const openDemo = async (page, theme, lang) => {
  await page.addInitScript(
    ([t, l]) => {
      window.__DOKI_BOOT__ = {
        theme: t,
        language: l,
        vaultUrlBase: 'vault://localhost',
        hasVault: true
      }
      localStorage.setItem('second-brain.tour.seen', '1')
    },
    [theme, lang]
  )
  await page.goto(`${base}/?world=ready&demo=${lang}`)
  await page.getByTestId('chat-pane').waitFor({ state: 'attached', timeout: 30000 })
}

/** 그래프 성장 재생을 영상으로 받아 그래프 자리만 잘라 애니메이션 WebP 로 */
const growth = async (lang) => {
  const out = `docs/media/${lang}-graph-growth.webp`
  if (only && !out.includes(only)) return
  const dir = await mkdtemp(join(tmpdir(), 'doki-growth-'))
  const context = await browser.newContext({
    viewport: VIEWPORT,
    colorScheme: 'dark',
    recordVideo: { dir, size: VIEWPORT }
  })
  const started = Date.now()
  const page = await context.newPage()
  await openDemo(page, 'dark', lang)
  await knowledge(page, 'graph')
  const button = page.getByTestId('graph-growth')
  await button.waitFor()
  await page.waitForFunction(() => {
    const b = document.querySelector('[data-testid="graph-growth"]')
    return b !== null && !b.hasAttribute('disabled')
  })
  const box = await page.getByTestId('graph-canvas').boundingBox()
  const from = (Date.now() - started) / 1000
  await button.click()
  await page.waitForFunction(
    () =>
      document.querySelector('[data-testid="graph-growth"]')?.getAttribute('aria-pressed') !==
      'true',
    null,
    { timeout: 60000 }
  )
  await page.waitForTimeout(1500)
  const video = page.video()
  await context.close()
  const webm = await video.path()
  const even = (n) => Math.floor(n / 2) * 2
  const crop = `crop=${even(box.width)}:${even(box.height)}:${even(box.x)}:${even(box.y)}`
  // 별 배경이 프레임마다 달라 GIF 는 10MB 를 넘는다 — 손실 압축 애니메이션 WebP(img2webp, libwebp)로 담는다
  execFileSync('ffmpeg', [
    '-loglevel',
    'error',
    '-ss',
    String(from),
    '-i',
    webm,
    '-vf',
    `${crop},fps=12,scale=860:-1:flags=lanczos`,
    join(dir, 'f%04d.png')
  ])
  const frames = (await readdir(dir)).filter((f) => f.endsWith('.png')).sort()
  execFileSync('img2webp', [
    '-loop',
    '0',
    '-lossy',
    '-q',
    '70',
    '-m',
    '4',
    '-d',
    '83',
    ...frames.map((f) => join(dir, f)),
    '-o',
    out
  ])
  await rm(dir, { recursive: true, force: true })
  console.log(out)
}

try {
  for (const lang of ['en', 'ko']) {
    for (const shot of SHOTS) {
      const out = `docs/media/${lang}-${shot.name}.png`
      if (only && !out.includes(only)) continue
      const theme = shot.theme ?? 'light'
      const page = await browser.newPage({
        viewport: VIEWPORT,
        deviceScaleFactor: 2,
        colorScheme: theme
      })
      await openDemo(page, theme, lang)
      await shot.prep(page, lang)
      // 늦게 뜨는 트리·배지·그래프가 자리를 잡게 둔다
      await page.waitForTimeout(shot.settle ?? 1200)
      await page.screenshot({ path: out })
      console.log(out)
      await page.close()
    }
    await growth(lang)
  }
} finally {
  await browser.close()
}
