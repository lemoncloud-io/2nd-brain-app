// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { clearMocks, mockIPC, mockWindows } from '@tauri-apps/api/mocks'
import { emit } from '@tauri-apps/api/event'
import { messages } from '../../../../shared/i18n'
import { createTauriApi } from './index'
import { watchDrops } from './open'
import { DROP_PATHS_EVENT, DROP_ZONE_ATTR, type DropPathsDetail } from '../drop-paths'

const ko = messages('ko')
type Reply = (args: Record<string, unknown>) => unknown

describe('Tauri 바깥 열기·창 어댑터', () => {
  let replies: Record<string, Reply>
  const calls: { cmd: string; args: unknown }[] = []

  beforeEach(() => {
    replies = {}
    calls.length = 0
    mockIPC((cmd, args) => {
      calls.push({ cmd, args })
      const reply = replies[cmd]
      if (!reply) throw new Error(`unexpected ${cmd}`)
      return reply((args ?? {}) as Record<string, unknown>)
    })
  })

  afterEach(() => clearMocks())

  it('주소·경로는 명령에 그대로 넘기고 반환은 void', async () => {
    replies['open_external'] = () => null
    replies['open_in_browser'] = () => null
    replies['reveal_in_finder'] = () => null
    replies['close_window'] = () => null
    const api = createTauriApi()
    await expect(api.openExternal('https://a.b')).resolves.toBeNull()
    await api.openInBrowser('wiki/a.html')
    await api.revealInFinder('wiki/a.md')
    await api.closeWindow()
    expect(calls.map((c) => [c.cmd, c.args])).toEqual([
      ['open_external', { url: 'https://a.b' }],
      ['open_in_browser', { rel: 'wiki/a.html' }],
      ['reveal_in_finder', { rel: 'wiki/a.md' }],
      ['close_window', {}]
    ])
  })

  it('Obsidian — 성공은 { ok, via }, 거절 종류는 사전 문장', async () => {
    const api = createTauriApi()
    replies['open_in_obsidian'] = (args) => {
      expect(args).toEqual({ rel: null })
      return { via: 'folder' }
    }
    await expect(api.openInObsidian()).resolves.toEqual({ ok: true, via: 'folder' })
    replies['open_in_obsidian'] = () => {
      throw { kind: 'no-vault' }
    }
    await expect(api.openInObsidian('a.md')).resolves.toEqual({ error: ko.common.noVault })
    replies['open_in_obsidian'] = () => {
      throw { kind: 'outside-vault' }
    }
    await expect(api.openInObsidian('../x')).resolves.toEqual({ error: ko.vaultMain.outsideVault })
  })
})

describe('drop zone — 창에 놓인 경로를 놓인 자리의 칸으로', () => {
  const got: { zone: string; paths: string[] }[] = []
  let stop: () => void = () => undefined
  const zone = (name: string): HTMLElement => {
    const el = document.createElement('div')
    el.setAttribute(DROP_ZONE_ATTR, '')
    const inner = document.createElement('span')
    el.append(inner)
    el.addEventListener(DROP_PATHS_EVENT, (e) =>
      got.push({ zone: name, paths: (e as CustomEvent<DropPathsDetail>).detail.paths })
    )
    document.body.append(el)
    return inner
  }
  // 듣기 등록·이벤트 전달 모두 비동기다 — 매크로 태스크 하나를 넘긴다
  const settle = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 0))
  // 앱 webview 의 크기(물리 px) — 0 이면 페이지가 webview 꼭대기부터 시작한다
  let webviewSize = { width: 0, height: 0 }

  beforeEach(() => {
    got.length = 0
    webviewSize = { width: 0, height: 0 }
    mockWindows('main')
    mockIPC((cmd) => (cmd === 'plugin:webview|webview_size' ? webviewSize : null), {
      shouldMockEvents: true
    })
    Object.defineProperty(window, 'devicePixelRatio', { value: 2, configurable: true })
  })

  afterEach(() => {
    stop()
    clearMocks()
    document.body.innerHTML = ''
  })

  it('drop zone: 물리 px 를 화면 배율로 나눈 자리의 칸에 경로를 보낸다', async () => {
    const clip = zone('clip')
    const chat = zone('chat')
    // 배율 2 — 물리 (200,100) 은 CSS (100,50)
    document.elementFromPoint = (x: number, y: number): Element | null =>
      x === 100 && y === 50 ? clip : x === 200 && y === 100 ? chat : null
    stop = watchDrops()
    await settle()
    await emit('tauri://drag-drop', {
      paths: ['/a/메모.md', '/b/r.pdf'],
      position: { x: 200, y: 100 }
    })
    await settle()
    await settle()
    expect(got).toEqual([{ zone: 'clip', paths: ['/a/메모.md', '/b/r.pdf'] }])
  })

  it('drop zone: macOS 는 점으로 주고 제목 표시줄만큼 아래로 민다 — 빼고, 배율로 나누지 않는다', async () => {
    const clip = zone('clip')
    const ua = vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 (Macintosh)')
    // 실측(12-01): webview 는 제목 표시줄까지 덮어 820 점, 페이지는 그 아래 788 — 놓은 자리 y 가 32 크다
    webviewSize = { width: window.innerWidth * 2, height: (window.innerHeight + 32) * 2 }
    document.elementFromPoint = (x: number, y: number): Element | null =>
      x === 100 && y === 50 ? clip : null
    stop = watchDrops()
    await settle()
    await emit('tauri://drag-drop', { paths: ['/a/x.md'], position: { x: 100, y: 82 } })
    await settle()
    await settle()
    ua.mockRestore()
    expect(got).toEqual([{ zone: 'clip', paths: ['/a/x.md'] }])
  })

  it.each([1.25, 1.5])(
    'drop zone: Windows 배율 %s 에서 물리 px 를 나눈 자리의 칸에 보낸다',
    async (ratio) => {
      const clip = zone('clip')
      Object.defineProperty(window, 'devicePixelRatio', { value: ratio, configurable: true })
      const ua = vi
        .spyOn(navigator, 'userAgent', 'get')
        .mockReturnValue('Mozilla/5.0 (Windows NT 10.0; Win64; x64) Edg/131.0')
      document.elementFromPoint = (x: number, y: number): Element | null =>
        x === 200 && y === 100 ? clip : null
      stop = watchDrops()
      await settle()
      await emit('tauri://drag-drop', {
        paths: ['/a/x.md'],
        position: { x: 200 * ratio, y: 100 * ratio }
      })
      await settle()
      await settle()
      ua.mockRestore()
      expect(got).toEqual([{ zone: 'clip', paths: ['/a/x.md'] }])
    }
  )

  it('drop zone: 받는 칸이 없는 자리에 놓으면 어느 칸에도 보내지 않는다', async () => {
    zone('clip')
    document.elementFromPoint = (): Element | null => document.body
    stop = watchDrops()
    await settle()
    await emit('tauri://drag-drop', { paths: ['/a/x.md'], position: { x: 10, y: 10 } })
    await settle()
    expect(got).toEqual([])
  })

  it('drop zone: 두 번 듣기를 걸어도 한 번 놓기는 한 번만 들어간다', async () => {
    const clip = zone('clip')
    document.elementFromPoint = (): Element | null => clip
    stop = watchDrops()
    watchDrops()
    await settle()
    await emit('tauri://drag-drop', { paths: ['/a/x.md'], position: { x: 0, y: 0 } })
    await settle()
    expect(got).toHaveLength(1)
  })
})
