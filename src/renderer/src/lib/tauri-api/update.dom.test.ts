// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { emit } from '@tauri-apps/api/event'
import type { UpdateState } from '../../../../shared/ipc-contract'
import { createTauriApi } from './index'

type Reply = (args: Record<string, unknown>) => unknown

describe('Tauri 업데이트 어댑터', () => {
  let replies: Record<string, Reply>
  const calls: string[] = []

  beforeEach(() => {
    replies = {}
    calls.length = 0
    mockIPC(
      (cmd, args) => {
        calls.push(cmd)
        const reply = replies[cmd]
        if (!reply) throw new Error(`unexpected ${cmd}`)
        return reply((args ?? {}) as Record<string, unknown>)
      },
      { shouldMockEvents: true }
    )
  })

  afterEach(() => clearMocks())

  it('상태·확인·설치는 명령에 그대로 잇고 상태 모양을 바꾸지 않는다', async () => {
    const failed: UpdateState = { kind: 'failed', during: 'check', detail: 'net down' }
    replies['update_get_state'] = () => failed
    replies['update_check'] = () => null
    replies['update_install'] = () => true
    const api = createTauriApi()
    expect(await api.getUpdateState()).toEqual(failed)
    await api.checkUpdate()
    expect(await api.installUpdate()).toBe(true)
    expect(calls).toEqual(['update_get_state', 'update_check', 'update_install'])
  })

  it('꺼진 앱의 상태도 그대로 읽는다', async () => {
    replies['update_get_state'] = () => ({ kind: 'off' })
    expect(await createTauriApi().getUpdateState()).toEqual({ kind: 'off' })
  })

  it('상태 변화 알림을 받고 해제하면 멈춘다', async () => {
    const got: UpdateState[] = []
    const off = createTauriApi().onUpdateChanged((s) => got.push(s))
    await new Promise((r) => setTimeout(r, 0))
    await emit('app:update-changed', { kind: 'checking' })
    await emit('app:update-changed', { kind: 'downloading', version: '0.2.0', percent: 50 })
    off()
    await emit('app:update-changed', { kind: 'latest' })
    expect(got).toEqual([
      { kind: 'checking' },
      { kind: 'downloading', version: '0.2.0', percent: 50 }
    ])
  })
})
