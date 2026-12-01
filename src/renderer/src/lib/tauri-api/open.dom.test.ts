// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { messages } from '../../../../shared/i18n'
import { createTauriApi } from './index'
import { rememberDrop } from './open'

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

  it('파일 경로 — 최근에 놓인 같은 이름의 경로, 없으면 빈 글', () => {
    const api = createTauriApi()
    rememberDrop(['/old/보고.pdf', '/tmp/a/보고.pdf', 'C:\\Users\\me\\메모.md'])
    expect(api.filePathForFile(new File(['x'], '보고.pdf'))).toBe('/tmp/a/보고.pdf')
    expect(api.filePathForFile(new File(['x'], '메모.md'))).toBe('C:\\Users\\me\\메모.md')
    expect(api.filePathForFile(new File(['x'], '없음.txt'))).toBe('')
    // 쓴 경로는 지운다 — 같은 이름을 또 찾으면 그 앞에 놓인 것
    expect(api.filePathForFile(new File(['x'], '보고.pdf'))).toBe('/old/보고.pdf')
    expect(api.filePathForFile(new File(['x'], '보고.pdf'))).toBe('')
  })

  it('파일 경로 — 놓은 지 오래된 경로는 고르기 창 파일에 쓰지 않는다', () => {
    vi.useFakeTimers()
    try {
      rememberDrop(['/a/옛.pdf'])
      vi.advanceTimersByTime(11_000)
      expect(createTauriApi().filePathForFile(new File(['x'], '옛.pdf'))).toBe('')
    } finally {
      vi.useRealTimers()
    }
  })
})
