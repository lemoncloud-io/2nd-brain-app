import { resolve } from 'path'
import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'

// Tauri 판이 띄우는 렌더러 웹 빌드(dist-web/). e2e-web/vite.config.ts 가 같은 옵션을 쓴다(optimizeDeps·alias) —
// 한쪽만 고치면 3D 화면이나 @renderer import 가 웹 e2e 에서만 깨진다.
// ui-hangul-ignore: 빌드 설정 주석
export default defineConfig({
  root: resolve('src/renderer'),
  base: './',
  // Tauri CLI 의 로그를 지우지 않는다
  clearScreen: false,
  server: {
    // src-tauri/tauri.conf.json devUrl 과 같은 값
    port: 5174,
    strictPort: true,
    watch: { ignored: ['**/src-tauri/**', '**/target/**'] }
  },
  build: {
    outDir: resolve('dist-web'),
    emptyOutDir: true
  },
  // 3D 캔버스는 lazy 로 불러온다 — dev 의 늦은 의존성 최적화가 React 를 두 벌 만들지 않게 미리 묶는다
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
