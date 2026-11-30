import { defineConfig } from '@playwright/test'

// 웹 e2e(플랜 s24) — 렌더러를 브라우저에서 가짜 백엔드(e2e-web/app/fake-backend.ts) 위에 띄운다. Electron·Rust 없이 돈다.
// spec 이 0개면 Playwright 가 "No tests found" 로 실패한다(--pass-with-no-tests 를 쓰지 않는다).
export default defineConfig({
  testDir: './e2e-web/specs',
  testMatch: '**/*.spec.ts',
  outputDir: './test-results-web',
  timeout: 30000,
  retries: process.env['CI'] ? 1 : 0,
  workers: process.env['CI'] ? 2 : undefined,
  use: {
    // 설치된 Google Chrome 을 쓴다 — Playwright 판마다 받는 headless shell 캐시에 묶이지 않는다(GitHub macOS 러너에도 있다).
    channel: 'chrome',
    baseURL: 'http://localhost:5176',
    screenshot: 'only-on-failure',
    trace: 'retain-on-failure'
  },
  webServer: {
    command: 'pnpm exec vite --config e2e-web/vite.config.ts',
    url: 'http://localhost:5176',
    reuseExistingServer: false,
    timeout: 120000
  }
})
