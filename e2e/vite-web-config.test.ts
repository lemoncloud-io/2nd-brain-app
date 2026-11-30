import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import type { PluginOption, UserConfig } from 'vite'
import electronConfig from '../electron.vite.config'
import webConfig from '../vite.web.config'

// Tauri 판 렌더러 웹 빌드(vite.web.config.ts)는 Electron 판 renderer 옵션과 같아야 한다 —
// optimizeDeps 가 어긋나면 3D 화면이 dev 에서 React 두 벌로 터지고, alias 가 어긋나면 @renderer import 가 한 판에서만 깨진다.
// ui-hangul-ignore: 테스트 주석

function pluginNames(plugins: PluginOption[] | undefined): string[] {
  const names: string[] = []
  const walk = (option: PluginOption): void => {
    if (!option) return
    if (Array.isArray(option)) return option.forEach(walk)
    if (typeof option === 'object' && 'name' in option) names.push(option.name)
  }
  ;(plugins ?? []).forEach(walk)
  return names.sort()
}

const renderer = (electronConfig as { renderer: UserConfig }).renderer
const web = webConfig as UserConfig

describe('vite.web.config.ts', () => {
  it('pre-bundles the same deps as the Electron renderer', () => {
    expect(web.optimizeDeps?.include).toEqual(renderer.optimizeDeps?.include)
  })

  it('resolves the same aliases as the Electron renderer', () => {
    expect(web.resolve?.alias).toEqual(renderer.resolve?.alias)
  })

  it('runs the same plugins as the Electron renderer', () => {
    expect(pluginNames(web.plugins)).toEqual(pluginNames(renderer.plugins))
    expect(pluginNames(web.plugins).length).toBeGreaterThan(0)
  })
})

describe('renderer CSP', () => {
  // Tauri IPC 는 mac ipc://localhost, Windows http://ipc.localhost 로 fetch 한다 — 막히면 느린 postMessage 로 떨어지며 오류를 남긴다
  it('lets the Tauri IPC through connect-src', () => {
    const html = readFileSync('src/renderer/index.html', 'utf8')
    const csp = /http-equiv="Content-Security-Policy"\s+content="([^"]+)"/.exec(html)?.[1] ?? ''
    const connect = csp
      .split(';')
      .map((part) => part.trim())
      .find((part) => part.startsWith('connect-src'))
      ?.split(/\s+/)
    expect(connect).toEqual(expect.arrayContaining(['ipc:', 'http://ipc.localhost']))
  })

  // 보관함 파일 — mac 은 vault:, Windows WebView2 는 http://vault.localhost 로 서빙된다. 한쪽만 열면 그쪽 OS 에서 그림·영상이 빈칸이다
  it('lets vault files through on both webview URL forms', () => {
    const html = readFileSync('src/renderer/index.html', 'utf8')
    const csp = /http-equiv="Content-Security-Policy"\s+content="([^"]+)"/.exec(html)?.[1] ?? ''
    for (const directive of ['img-src', 'media-src', 'connect-src', 'frame-src']) {
      const sources = csp
        .split(';')
        .map((part) => part.trim())
        .find((part) => part.startsWith(directive))
        ?.split(/\s+/)
      expect(sources, directive).toEqual(
        expect.arrayContaining(['vault:', 'http://vault.localhost'])
      )
    }
  })
})
