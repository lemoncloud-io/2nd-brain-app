import { resolve } from 'node:path'
import { defineConfig } from 'vitest/config'

export default defineConfig({
  // 앱과 같은 별칭 — 컴포넌트가 `@renderer/...` 로 서로를 부른다(vite.web.config.ts 와 같은 값)
  resolve: { alias: { '@renderer': resolve('src/renderer/src') } },
  test: {
    setupFiles: ['src/shared/i18n/test-setup.ts'],
    // Playwright 웹 e2e(`e2e-web/**/*.spec.ts`)는 여기 안 걸린다 — vitest 는 src 의 단위·DOM 테스트만 돈다
    include: ['src/**/*.test.ts', 'src/**/*.test.tsx']
  }
})
