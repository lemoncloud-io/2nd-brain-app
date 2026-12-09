import { resolve } from 'path'
import { mkdirSync, appendFileSync, writeFileSync } from 'fs'
import { defineConfig, type Plugin } from 'vite'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'

// Tauri 판이 띄우는 렌더러 웹 빌드(dist-web/). e2e-web/vite.config.ts 가 같은 옵션을 쓴다(optimizeDeps·alias) —
// 한쪽만 고치면 3D 화면이나 @renderer import 가 웹 e2e 에서만 깨진다.
// ui-hangul-ignore: 빌드 설정 주석

/**
 * 3D 그래프 성능 탐침(src/renderer/src/lib/graph-perf-probe.ts)이 보낸 결과를 받아 적는다 — dev 서버에만 있고
 * VITE_DOKI_GRAPH_PERF 를 줬을 때만 단다. 적는 곳은 DOKI_GRAPH_PERF_OUT(기본 /tmp/doki-graph-perf)
 */
const graphPerfSink = (): Plugin => ({
  name: 'doki-graph-perf-sink',
  apply: 'serve',
  configureServer(server) {
    const out = process.env['DOKI_GRAPH_PERF_OUT'] ?? '/tmp/doki-graph-perf'
    mkdirSync(out, { recursive: true })
    server.middlewares.use('/__doki-graph-perf', (req, res) => {
      let body = ''
      req.on('data', (chunk: Buffer) => (body += chunk.toString()))
      req.on('end', () => {
        const message = JSON.parse(body) as {
          file: string
          line?: unknown
          png?: string
          done?: boolean
        }
        const file = resolve(out, message.file.replace(/[^\w.-]/g, '_'))
        if (message.png) writeFileSync(file, Buffer.from(message.png, 'base64'))
        else if (message.line) appendFileSync(file, JSON.stringify(message.line) + '\n')
        else if (message.done) appendFileSync(resolve(out, 'done.log'), message.file + '\n')
        res.end('ok')
      })
    })
  }
})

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
  plugins: [
    react(),
    tailwindcss(),
    ...(process.env['VITE_DOKI_GRAPH_PERF'] ? [graphPerfSink()] : [])
  ]
})
