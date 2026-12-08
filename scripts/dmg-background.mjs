#!/usr/bin/env node
// macOS 설치 창(DMG) 배경 — Doki 아이콘 → Applications 자리 사이에 끌기 화살표와 한 줄 안내(Onlook 레퍼런스, 2026-12-08).
// 크기·아이콘 자리는 src-tauri/tauri.conf.json bundle.macOS.dmg 에서 읽는다 — 자리를 옮기면 이 스크립트를 다시 돌린다
// (그림 크기와 창 크기가 같은지는 src-tauri/tests/release_config.rs 가 본다).
// 사용: node scripts/dmg-background.mjs → src-tauri/dmg/background.png
// ui-hangul-ignore: 설치 창 그림 문구(설치 창은 앱 사전 밖이라 한국어·영어를 같이 그린다)
import { mkdir, readFile, writeFile } from 'node:fs/promises'
import { chromium } from '@playwright/test'

// 크기·아이콘 자리의 정본은 tauri.conf.json bundle.macOS.dmg — 그 값을 읽어 그린다(아이콘 가운데 좌표)
const dmg = JSON.parse(await readFile('src-tauri/tauri.conf.json', 'utf8')).bundle.macOS.dmg
const { width: WIDTH, height: HEIGHT } = dmg.windowSize
const APP_X = dmg.appPosition.x
const APPS_X = dmg.applicationFolderPosition.x
const ICON_Y = dmg.appPosition.y

// 안내는 아이콘 위 큰 제목이 먼저 읽히고, 화살표는 굵은 실선이다(Onlook 설치 창처럼 — 2026-12-08 UI 리뷰)
const ARROW = APPS_X - APP_X - 156
const html = `<!doctype html>
<html><head><meta charset="utf-8"><style>
  html, body { margin: 0; width: ${WIDTH}px; height: ${HEIGHT}px; }
  body {
    background: #fafafa;
    font-family: -apple-system, 'Apple SD Gothic Neo', 'Pretendard', sans-serif;
    color: #0a0a0a; position: relative; overflow: hidden;
  }
  .title { position: absolute; left: 0; right: 0; top: 48px; text-align: center; }
  .title p { margin: 0; }
  .ko { font-size: 22px; font-weight: 600; letter-spacing: -0.02em; }
  .en { margin-top: 8px; font-size: 14px; color: #525252; }
  .arrow { position: absolute; left: ${APP_X + 78}px; top: ${ICON_Y - 14}px; width: ${ARROW}px; height: 28px; }
</style></head><body>
  <div class="title">
    <p class="ko">Doki를 Applications 폴더로 끌어 놓으세요</p>
    <p class="en">Drag Doki into your Applications folder</p>
  </div>
  <svg class="arrow" viewBox="0 0 ${ARROW} 28" fill="none" stroke="#262626" stroke-width="3" stroke-linecap="round" stroke-linejoin="round">
    <path d="M3 14 H${ARROW - 4}" />
    <path d="M${ARROW - 14} 5 L${ARROW - 4} 14 L${ARROW - 14} 23" />
  </svg>
</body></html>`

const browser = await chromium.launch({ channel: 'chrome' })
try {
  const page = await browser.newPage({
    viewport: { width: WIDTH, height: HEIGHT },
    deviceScaleFactor: 1
  })
  await page.setContent(html)
  const png = await page.screenshot({ omitBackground: false })
  await mkdir('src-tauri/dmg', { recursive: true })
  await writeFile('src-tauri/dmg/background.png', png)
  console.log(`src-tauri/dmg/background.png ${WIDTH}x${HEIGHT} ${Math.round(png.length / 1024)} KB`)
} finally {
  await browser.close()
}
