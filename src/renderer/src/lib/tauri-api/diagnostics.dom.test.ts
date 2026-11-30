// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { messages } from '../../../../shared/i18n'
import { diagnosticsApi, isCloseTabKey, stamp } from './diagnostics'

const ko = messages('ko')

const key = (init: KeyboardEventInit): KeyboardEvent =>
  new KeyboardEvent('keydown', { code: 'KeyW', cancelable: true, ...init })

describe('Tauri 문제 해결 어댑터', () => {
  let replies: Record<string, (args: Record<string, unknown>) => unknown>

  beforeEach(() => {
    replies = {}
    mockIPC((cmd, args) => {
      const reply = replies[cmd]
      if (!reply) throw new Error('unexpected ' + cmd)
      return reply((args ?? {}) as Record<string, unknown>)
    })
  })

  afterEach(() => clearMocks())

  it('내보내기 — 저장 창 문구는 사전, 실패는 원문을 담은 Error', async () => {
    replies['diagnostics_export'] = (args) => {
      const text = args.text as { title: string; fileName: string }
      expect(text.title).toBe(ko.diagnostics.exportTitle)
      expect(text.fileName).toMatch(/^2nd-brain-진단-\d{8}-\d{6}\.zip$/)
      return '/x/diag.zip'
    }
    expect(await diagnosticsApi.exportDiagnostics()).toBe('/x/diag.zip')
    replies['diagnostics_export'] = () => null
    expect(await diagnosticsApi.exportDiagnostics()).toBeNull()
    replies['diagnostics_export'] = () => {
      throw { code: 'export-failed', detail: 'disk full' }
    }
    await expect(diagnosticsApi.exportDiagnostics()).rejects.toThrow('disk full')
  })

  it('개발자 모드 — 묻는 창 문구를 넘기고, 꺼진 채 개발자 도구는 거절', async () => {
    replies['diagnostics_set_developer_mode'] = (args) => {
      expect(args).toEqual({
        on: true,
        confirm: {
          title: ko.diagnostics.developerModeConfirmTitle,
          detail: ko.diagnostics.developerModeConfirmDetail,
          confirm: ko.diagnostics.developerModeConfirm,
          cancel: ko.diagnostics.cancel
        }
      })
      return { developerMode: true, traceStartedAt: null }
    }
    expect(await diagnosticsApi.setDeveloperMode(true)).toEqual({
      developerMode: true,
      traceStartedAt: null
    })
    replies['diagnostics_open_devtools'] = () => {
      throw { code: 'developer-mode-off', detail: '' }
    }
    await expect(diagnosticsApi.openDevTools()).rejects.toThrow('developer-mode-off')
  })

  it('⌘W·Ctrl+W 만 탭 닫기 — 해제하면 더 부르지 않는다', () => {
    expect(isCloseTabKey(key({ metaKey: true }), true)).toBe(true)
    expect(isCloseTabKey(key({ metaKey: true, isComposing: true }), true)).toBe(false)
    expect(isCloseTabKey(key({ ctrlKey: true }), true)).toBe(false)
    expect(isCloseTabKey(key({ ctrlKey: true }), false)).toBe(true)
    expect(isCloseTabKey(key({ metaKey: true }), false)).toBe(false)
    expect(isCloseTabKey(key({ metaKey: true, shiftKey: true }), true)).toBe(false)
    expect(isCloseTabKey(key({ metaKey: true, repeat: true }), true)).toBe(false)
    expect(isCloseTabKey(key({ metaKey: true, code: 'KeyQ' }), true)).toBe(false)

    const listener = vi.fn()
    const stop = diagnosticsApi.onCloseCurrentTab(listener)
    // jsdom 은 macOS 가 아니다 — Ctrl+W
    const event = key({ ctrlKey: true })
    window.dispatchEvent(event)
    expect(listener).toHaveBeenCalledTimes(1)
    expect(event.defaultPrevented).toBe(true)
    stop()
    window.dispatchEvent(key({ ctrlKey: true }))
    expect(listener).toHaveBeenCalledTimes(1)
  })

  it('파일 이름 시각은 지역 시각 두 자리씩', () => {
    expect(stamp(new Date(2026, 0, 2, 3, 4, 5))).toBe('20260102-030405')
  })
})
