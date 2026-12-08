#!/usr/bin/env node
// 첫 실행 덮개(그리고 소개 투어)의 앱 모습 그림을 웹 e2e 가짜 백엔드 화면에서 찍어 webp 로 둔다.
// 그림에는 가짜 보관함(e2e-web/app)만 나온다 — 실제 사용자 자료가 들어가지 않는다.
// 먼저 e2e 개발 서버를 띄운다: pnpm exec vite --config e2e-web/vite.config.ts
// 사용: node scripts/capture-ui-shots.mjs [서버 주소, 기본 http://localhost:5176]
import { writeFile } from 'node:fs/promises'
import { chromium } from '@playwright/test'

const base = process.argv[2] ?? 'http://localhost:5176'
const SHOTS = [
  {
    out: 'src/renderer/src/assets/onboarding-mockup.webp',
    query: 'world=ready',
    viewport: { width: 1280, height: 800 }
  }
]

const browser = await chromium.launch({ channel: 'chrome' })
try {
  for (const shot of SHOTS) {
    const page = await browser.newPage({ viewport: shot.viewport, deviceScaleFactor: 1 })
    await page.goto(`${base}/?${shot.query}`)
    await page.getByTestId('chat-pane').waitFor({ state: 'attached', timeout: 30000 })
    // 늦게 뜨는 트리·배지가 자리를 잡게 둔다
    await page.waitForTimeout(1000)
    const png = await page.screenshot()
    // 브라우저가 webp 로 다시 담는다 — 따로 설치할 도구가 없다
    const webp = await page.evaluate(async (b64) => {
      const img = new Image()
      img.src = 'data:image/png;base64,' + b64
      await img.decode()
      const canvas = document.createElement('canvas')
      canvas.width = img.width
      canvas.height = img.height
      canvas.getContext('2d')?.drawImage(img, 0, 0)
      return canvas.toDataURL('image/webp', 0.82).split(',')[1]
    }, png.toString('base64'))
    const bytes = Buffer.from(webp, 'base64')
    await writeFile(shot.out, bytes)
    console.log(`${shot.out} ${Math.round(bytes.length / 1024)} KB`)
    await page.close()
  }
} finally {
  await browser.close()
}
