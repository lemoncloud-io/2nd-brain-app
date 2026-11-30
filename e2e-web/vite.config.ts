import { resolve } from 'path'
import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'

// 웹 e2e 입구 — 렌더러(src/renderer)를 가짜 백엔드 위에 띄운다(플랜 s24). 렌더러 옵션은 vite.web.config.ts 와 같게 둔다.
// ui-hangul-ignore: 빌드 설정 주석
export default defineConfig({
  root: resolve('e2e-web/app'),
  clearScreen: false,
  server: {
    port: 5176,
    strictPort: true,
    fs: { allow: [resolve('.')] }
  },
  optimizeDeps: {
    include: [
      'react-force-graph-3d',
      'three',
      'three/examples/jsm/postprocessing/UnrealBloomPass.js'
    ]
  },
  resolve: {
    alias: {
      '@renderer': resolve('src/renderer/src')
    }
  },
  plugins: [react(), tailwindcss()]
})
