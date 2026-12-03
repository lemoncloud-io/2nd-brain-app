// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, expectTypeOf, it, vi } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { emit } from '@tauri-apps/api/event'
import { commands } from '../../../../shared/ipc/bindings'
import type { AppInfo } from '../../../../shared/ipc-contract'
import { createTauriApi, isTauri } from './index'

type Call = { cmd: string; args: unknown }

describe('Tauri window.api adapter', () => {
  let calls: Call[]

  beforeEach(() => {
    calls = []
    mockIPC(
      (cmd, args) => {
        calls.push({ cmd, args })
        if (cmd === 'settings_set_language') return (args as { language: string }).language
        if (cmd === 'app_get_info')
          return { version: '1.0.0', platform: 'darwin', runtimeVersion: 'tauri 2' }
        return null
      },
      { shouldMockEvents: true }
    )
  })

  afterEach(() => {
    clearMocks()
    delete window.__DOKI_BOOT__
  })

  it('knows it runs inside Tauri', () => {
    expect(isTauri()).toBe(true)
  })

  it('calls the Rust command by name with named arguments', async () => {
    const api = createTauriApi()
    await expect(api.setLanguage('en')).resolves.toBe('en')
    await api.setOnboardingPurpose('note')
    expect(calls).toEqual([
      { cmd: 'settings_set_language', args: { language: 'en' } },
      { cmd: 'settings_set_onboarding_purpose', args: { text: 'note' } }
    ])
  })

  it('delivers the language-changed push to subscribers until they unsubscribe', async () => {
    const api = createTauriApi()
    const seen: string[] = []
    const off = api.onLanguageChanged((lang) => seen.push(lang))
    await vi.waitFor(async () => {
      await emit('app:language-changed', 'en')
      expect(seen).toEqual(['en'])
    })
    off()
    await emit('app:language-changed', 'ko')
    expect(seen).toEqual(['en'])
  })

  it('reads the first-paint values Rust planted, defaulting when absent', () => {
    const api = createTauriApi()
    expect([api.initialTheme(), api.initialLanguage()]).toEqual(['light', 'ko'])
    window.__DOKI_BOOT__ = {
      theme: 'dark',
      language: 'en',
      vaultOrigin: 'vault://localhost',
      hasVault: true
    }
    expect([api.initialTheme(), api.initialLanguage()]).toEqual(['dark', 'en'])
  })

  it('fails methods that are not ported yet instead of hanging, and says so once', async () => {
    const api = createTauriApi()
    const errors = vi.spyOn(console, 'error').mockImplementation(() => undefined)
    await expect(api.getProcessMetrics()).rejects.toThrow('not-ported: getProcessMetrics')
    await expect(api.getProcessMetrics()).rejects.toThrow('not-ported: getProcessMetrics')
    expect(
      errors.mock.calls.filter(([m]) => m === '[tauri-api] not-ported: getProcessMetrics')
    ).toHaveLength(1)
    errors.mockRestore()
    expect(api.onUpdateChanged(() => undefined)).toBeTypeOf('function')
    // await window.api 같은 thenable 판정에 걸리지 않는다
    expect((api as unknown as { then?: unknown }).then).toBeUndefined()
  })

  it('keeps generated binding types concrete (no any leaking into AppApi)', () => {
    expectTypeOf<Awaited<ReturnType<typeof commands.appGetInfo>>>().not.toBeAny()
    expectTypeOf<Awaited<ReturnType<typeof commands.appGetInfo>>>().toMatchTypeOf<AppInfo>()
    expectTypeOf<Parameters<typeof commands.settingsSetTheme>[0]>().toEqualTypeOf<
      'light' | 'dark'
    >()
  })
})
