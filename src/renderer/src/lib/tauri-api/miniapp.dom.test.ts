// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { messages } from '../../../../shared/i18n'
import { miniAppApi } from './miniapp'

const ko = messages('ko')

describe('Tauri 미니앱 어댑터', () => {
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

  it('목록은 그대로, 열기 실패는 사전 문장을 담은 Error', async () => {
    replies['miniapp_list'] = () => [
      { kind: 'ready', id: 'hello', title: 'Hi', entry: 'index.html' }
    ]
    expect(await miniAppApi.listMiniApps()).toEqual([
      { kind: 'ready', id: 'hello', title: 'Hi', entry: 'index.html' }
    ])
    replies['miniapp_open'] = (args) => {
      expect(args).toEqual({ id: 'hello' })
      return null
    }
    await expect(miniAppApi.openMiniApp('hello')).resolves.toBeUndefined()
    replies['miniapp_open'] = () => {
      throw { code: 'mini-app-missing', detail: 'gone: Missing' }
    }
    await expect(miniAppApi.openMiniApp('gone')).rejects.toThrow(ko.miniApp.missing)
    replies['miniapp_open'] = () => {
      throw { code: 'mini-app-open-failed', detail: 'boom' }
    }
    await expect(miniAppApi.openMiniApp('hello')).rejects.toThrow(ko.miniApp.openFailed)
  })
})
