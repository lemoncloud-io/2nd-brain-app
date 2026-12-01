// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { emit } from '@tauri-apps/api/event'
import { messages } from '../../../../shared/i18n'
import type { WebState } from '../../../../shared/ipc-contract'
import { createTauriApi } from './index'

const ko = messages('ko')
type Reply = (args: Record<string, unknown>) => unknown

describe('Tauri 웹 탭 어댑터', () => {
  let replies: Record<string, Reply>
  let calls: { cmd: string; args: Record<string, unknown> }[]

  beforeEach(() => {
    replies = {}
    calls = []
    mockIPC(
      (cmd, args) => {
        calls.push({ cmd, args: (args ?? {}) as Record<string, unknown> })
        const reply = replies[cmd]
        if (!reply) throw new Error(`unexpected ${cmd}`)
        return reply((args ?? {}) as Record<string, unknown>)
      },
      { shouldMockEvents: true }
    )
  })

  afterEach(() => clearMocks())

  it('탭 id·주소·자리를 그대로 Rust 명령에 싣는다', async () => {
    for (const cmd of [
      'web_ensure',
      'web_set_bounds',
      'web_close',
      'web_back',
      'web_forward',
      'web_reload',
      'web_stop'
    ]) {
      replies[cmd] = () => undefined
    }
    replies['web_navigate'] = () => true
    const api = createTauriApi()
    await api.webEnsure('t1', 'https://example.com/')
    expect(await api.webNavigate('t1', 'https://example.com/b')).toBe(true)
    await api.webSetBounds('t1', { x: 1, y: 2, width: 3, height: 4 })
    await api.webSetBounds('t1', null)
    await Promise.all([api.webBack('t1'), api.webForward('t1'), api.webReload('t1')])
    await api.webStop('t1')
    await api.webClose('t1')
    expect(calls.map((c) => c.cmd)).toEqual([
      'web_ensure',
      'web_navigate',
      'web_set_bounds',
      'web_set_bounds',
      'web_back',
      'web_forward',
      'web_reload',
      'web_stop',
      'web_close'
    ])
    expect(calls[2]?.args).toEqual({ tabId: 't1', rect: { x: 1, y: 2, width: 3, height: 4 } })
    expect(calls[3]?.args).toEqual({ tabId: 't1', rect: null })
  })

  it('담기 결과는 AddResult 로, 거절은 사전 문장으로', async () => {
    const api = createTauriApi()
    replies['web_clip'] = () => ({ status: 'added', path: '/v/Clippings/a.md' })
    expect(await api.webClip('t1')).toEqual({ ok: true, path: '/v/Clippings/a.md' })
    replies['web_clip'] = () => ({
      status: 'refused',
      reason: { kind: 'page-too-big', megabytes: 10 }
    })
    expect(await api.webClip('t1')).toEqual({ ok: false, reason: ko.clipMain.pageTooBig(10) })
    replies['web_clip'] = () => ({ status: 'refused', reason: { kind: 'page-unreadable' } })
    expect(await api.webClip('t1')).toEqual({ ok: false, reason: ko.clipMain.pageUnreadable })
    replies['web_clip'] = () => ({ status: 'refused', reason: { kind: 'page-saving' } })
    expect(await api.webClip('t1')).toEqual({ ok: false, reason: ko.clipMain.pageSaving })
  })

  it('못 찍으면 null, 주소 거절은 false — 명령이 실패해도 화면이 기다리지 않는다', async () => {
    const api = createTauriApi()
    replies['web_capture'] = () => 'data:image/png;base64,AAAA'
    expect(await api.webCapture('t1')).toBe('data:image/png;base64,AAAA')
    replies['web_capture'] = () => {
      throw new Error('boom')
    }
    expect(await api.webCapture('t1')).toBeNull()
    replies['web_navigate'] = () => {
      throw new Error('boom')
    }
    expect(await api.webNavigate('t1', 'https://example.com/')).toBe(false)
  })

  it('상태·새 창 요청은 이벤트로 받고 단축키는 오지 않는다', async () => {
    const api = createTauriApi()
    const states: WebState[] = []
    const opens: string[] = []
    const keys: unknown[] = []
    const offState = api.onWebState((s) => states.push(s))
    const offOpen = api.onWebOpenRequest((url) => opens.push(url))
    const offKey = api.onWebShortcut((k) => keys.push(k))
    await new Promise((r) => setTimeout(r, 0))
    const state: WebState = {
      tabId: 't1',
      url: 'https://example.com/',
      title: 'Example',
      loading: false,
      canGoBack: false,
      canGoForward: false,
      error: null
    }
    await emit('web:state', state)
    await emit('web:open-request', 'https://popup.example/')
    expect(states).toEqual([state])
    expect(opens).toEqual(['https://popup.example/'])
    expect(keys).toEqual([])
    offState()
    offOpen()
    offKey()
  })
})
