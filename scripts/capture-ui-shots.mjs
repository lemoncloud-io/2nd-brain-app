#!/usr/bin/env node
// 첫 실행 덮개와 소개 투어의 앱 모습 그림을 웹 e2e 가짜 백엔드 화면에서 찍어 webp 로 둔다.
// 그림에는 가짜 보관함(e2e-web/app)만 나온다 — 실제 사용자 자료가 들어가지 않는다.
// 먼저 e2e 개발 서버를 띄운다: pnpm exec vite --config e2e-web/vite.config.ts
// 사용: node scripts/capture-ui-shots.mjs [서버 주소, 기본 http://localhost:5176]
import { writeFile } from 'node:fs/promises'
import { chromium } from '@playwright/test'

const base = process.argv[2] ?? 'http://localhost:5176'
const VIEWPORT = { width: 1280, height: 800 }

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

// 투어 그림은 대화상자 폭에 가득 찬다 — 단계마다 그 자리만 잘라(clip, 640×400) 1.5 배로 찍는다(글자가 읽히게)
const SHOTS = [
  { out: 'src/renderer/src/assets/onboarding-mockup.webp' },
  {
    out: 'src/renderer/src/assets/tour-vault.webp',
    clip: { x: 0, y: 0 },
    prep: (p) => openDoc(p, 'wiki/keep-page.md')
  },
  {
    out: 'src/renderer/src/assets/tour-sources.webp',
    clip: { x: 240, y: 0 },
    prep: (p) => knowledge(p, 'sources')
  },
  {
    out: 'src/renderer/src/assets/tour-ingest.webp',
    clip: { x: 640, y: 0 },
    prep: (p) => p.getByTestId('chat-tab-ingest').click()
  },
  {
    out: 'src/renderer/src/assets/tour-review.webp',
    clip: { x: 240, y: 0 },
    prep: (p) => knowledge(p, 'review')
  },
  {
    out: 'src/renderer/src/assets/tour-chat.webp',
    clip: { x: 640, y: 0 },
    prep: async (p) => {
      await p.getByTestId('chat-tab-chat').click()
      await p.getByTestId('chat-input').fill('keep 페이지가 뭐야')
      await p.getByTestId('chat-ask').click()
      await p.getByTestId('chat-turn-elapsed').waitFor()
    }
  },
  {
    out: 'src/renderer/src/assets/tour-ask.webp',
    clip: { x: 240, y: 0 },
    prep: async (p) => {
      await openDoc(p, 'wiki/keep-page.md')
      await p.getByTestId('wiki-reader').locator('p').first().selectText()
      await p.getByTestId('ask-selection').waitFor()
    }
  },
  {
    out: 'src/renderer/src/assets/tour-team.webp',
    clip: { x: 240, y: 60 },
    prep: async (p) => {
      await p.getByTestId('nav-settings').click()
      await p.locator('#settings-github').scrollIntoViewIfNeeded()
    }
  }
]

const only = process.argv[3]
const browser = await chromium.launch({ channel: 'chrome' })
try {
  for (const shot of SHOTS.filter((s) => !only || s.out.includes(only))) {
    const page = await browser.newPage({
      viewport: VIEWPORT,
      deviceScaleFactor: shot.clip ? 1.5 : 1
    })
    await page.goto(`${base}/?world=ready`)
    await page.getByTestId('chat-pane').waitFor({ state: 'attached', timeout: 30000 })
    if (shot.prep) await shot.prep(page)
    // 늦게 뜨는 트리·배지가 자리를 잡게 둔다
    await page.waitForTimeout(1000)
    const png = await page.screenshot(
      shot.clip ? { clip: { ...shot.clip, width: 640, height: 400 } } : {}
    )
    // 브라우저가 webp 로 다시 담는다 — 따로 설치할 도구가 없다
    const webp = await page.evaluate(
      async ([b64, scale]) => {
        const img = new Image()
        img.src = 'data:image/png;base64,' + b64
        await img.decode()
        const canvas = document.createElement('canvas')
        canvas.width = Math.round(img.width * scale)
        canvas.height = Math.round(img.height * scale)
        canvas.getContext('2d')?.drawImage(img, 0, 0, canvas.width, canvas.height)
        return canvas.toDataURL('image/webp', 0.82).split(',')[1]
      },
      [png.toString('base64'), 1]
    )
    const bytes = Buffer.from(webp, 'base64')
    await writeFile(shot.out, bytes)
    console.log(`${shot.out} ${Math.round(bytes.length / 1024)} KB`)
    await page.close()
  }
} finally {
  await browser.close()
}
