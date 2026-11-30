import { resolve } from 'path'
import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'

// Tauri 판이 띄우는 렌더러 웹 빌드(dist-web/). 렌더러 옵션은 electron.vite.config.ts 의 renderer 와 같게 둔다 —
// 한쪽만 고치면 3D 화면(optimizeDeps)이나 @renderer import(alias)가 한 판에서만 깨진다.
// ui-hangul-ignore: 빌드 설정 주석
export default defineConfig({
  root: resolve('src/renderer'),
  base: './',
  // Tauri CLI 의 로그를 지우지 않는다
  clearScreen: false,
  server: {
    // electron-vite dev(5173)와 같이 띄워도 부딪히지 않게 — src-tauri/tauri.conf.json devUrl 과 같은 값
    port: 5174,
    strictPort: true,
    watch: { ignored: ['**/src-tauri/**', '**/target/**'] }
  },
  build: {
    outDir: resolve('dist-web'),
    emptyOutDir: true
  },
  // 3D 캔버스는 lazy 로 불러온다 — electron.vite.config.ts 의 같은 줄 주석 참고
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
