// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { DETAIL_MARK, layeredFailure } from '../../../../shared/engine-failure'
import { messages } from '../../../../shared/i18n'
import { toEngineEvent } from './engine'
import { createTauriApi } from './index'

const ko = messages('ko')
type Reply = (args: Record<string, unknown>) => unknown

describe('Tauri 엔진 CLI 어댑터', () => {
  let replies: Record<string, Reply>

  beforeEach(() => {
    replies = {}
    mockIPC((cmd, args) => {
      const reply = replies[cmd]
      if (!reply) throw new Error(`unexpected ${cmd}`)
      return reply((args ?? {}) as Record<string, unknown>)
    })
  })

  afterEach(() => clearMocks())

  const auth = { loggedIn: false, email: null, authMethod: null, unknown: false }

  it('상태 — 못 찾은 사유는 사전 문장, 없는 값은 키째 뺀다', async () => {
    replies['engine_get_status'] = () => ({
      engine: 'claude',
      cli: { missing: true, kind: 'not-installed', label: 'Claude Code', detail: '' },
      auth
    })
    const api = createTauriApi()
    expect(await api.getEngineStatus()).toEqual({
      engine: 'claude',
      cli: { missing: true, reason: ko.engineMain.cli.notInstalled('Claude Code') },
      auth: { loggedIn: false }
    })
    replies['engine_get_status'] = () => ({
      engine: 'claude',
      cli: {
        missing: true,
        kind: 'spawn-failed',
        label: 'Claude Code',
        detail: '/x/claude: EACCES'
      },
      auth: { ...auth, unknown: true }
    })
    expect(await api.getEngineStatus()).toEqual({
      engine: 'claude',
      cli: {
        missing: true,
        reason: ko.engineMain.cli.spawnFailed('Claude Code', '/x/claude: EACCES')
      },
      auth: { loggedIn: false, unknown: true }
    })
    replies['engine_get_status'] = () => ({
      engine: 'codex',
      cli: { path: '/bin/codex', version: '0.1' },
      auth: { loggedIn: true, email: 'a@b.c', authMethod: 'chatgpt', unknown: false }
    })
    expect(await api.getEngineStatus()).toEqual({
      engine: 'codex',
      cli: { path: '/bin/codex', version: '0.1' },
      auth: { loggedIn: true, email: 'a@b.c', authMethod: 'chatgpt' }
    })
  })

  it('설정 — 빈 값은 null 로 보내고 받은 null 은 키째 뺀다', async () => {
    const seen: unknown[] = []
    replies['engine_set_settings'] = (args) => {
      seen.push(args)
      return { engine: 'claude', model: 'opus', draftModel: null, effort: null }
    }
    replies['engine_get_settings'] = () => ({
      engine: 'codex',
      model: null,
      draftModel: null,
      effort: 'high'
    })
    const api = createTauriApi()
    expect(await api.setEngineSettings({ engine: 'claude', model: 'opus' })).toEqual({
      engine: 'claude',
      model: 'opus'
    })
    expect(seen).toEqual([
      { settings: { engine: 'claude', model: 'opus', draftModel: null, effort: null } }
    ])
    expect(await api.getEngineSettings()).toEqual({ engine: 'codex', effort: 'high' })
  })

  it('설치 결과 — 성공은 버전, 실패는 사유·원문', async () => {
    replies['engine_install'] = () => ({ ok: true, version: '2.1', reason: null, detail: '' })
    const api = createTauriApi()
    expect(await api.installEngine()).toEqual({ ok: true, version: '2.1' })
    replies['engine_install'] = () => ({ ok: false, version: null, reason: 'timeout', detail: 'x' })
    expect(await api.installEngine()).toEqual({ ok: false, reason: 'timeout', detail: 'x' })
  })

  it('로그인·로그아웃 실패는 문장 하나를 든 Error', async () => {
    replies['engine_start_login'] = () => {
      throw { code: 'login-failed', detail: 'spawn ENOENT' }
    }
    replies['engine_logout'] = () => {
      throw { code: 'logout-failed', detail: 'not logged in' }
    }
    const api = createTauriApi()
    await expect(api.startEngineLogin()).rejects.toThrow(
      `${ko.engineMain.unknownError}${DETAIL_MARK}spawn ENOENT`
    )
    await expect(api.logoutEngine()).rejects.toThrow('not logged in')
    replies['engine_start_login'] = () => {
      throw { code: 'cli-spawn-failed', detail: 'Claude Code\n/x/claude: EACCES' }
    }
    await expect(api.startEngineLogin()).rejects.toThrow(
      ko.engineMain.cli.spawnFailed('Claude Code', '/x/claude: EACCES')
    )
    replies['engine_start_login'] = () => null
    await expect(api.startEngineLogin()).resolves.toBeUndefined()
  })

  it('사용량 — fresh 는 true 일 때만', async () => {
    const seen: unknown[] = []
    replies['usage_get_account'] = (args) => {
      seen.push(args)
      return null
    }
    const api = createTauriApi()
    await api.getAccountUsage()
    await api.getAccountUsage(true)
    expect(seen).toEqual([{ fresh: false }, { fresh: true }])
  })
})

describe('엔진 이벤트 변환', () => {
  it('실패 종류 → 사전 문장, 나머지는 그대로', () => {
    expect(toEngineEvent({ type: 'text', text: '가' })).toEqual({ type: 'text', text: '가' })
    expect(toEngineEvent({ type: 'fail', reason: 'engine', detail: 'boom' })).toEqual({
      type: 'error',
      message: layeredFailure('boom')
    })
    expect(toEngineEvent({ type: 'fail', reason: 'ingest-running', detail: '' })).toEqual({
      type: 'error',
      message: ko.engineMain.ingestRunning
    })
    expect(toEngineEvent({ type: 'fail', reason: 'timed-out', detail: '' })).toEqual({
      type: 'error',
      message: ko.engineMain.timedOut
    })
    expect(toEngineEvent({ type: 'fail', reason: 'not-finished', detail: 'tail' })).toEqual({
      type: 'error',
      message: `${ko.engineMain.notFinished}${DETAIL_MARK}tail`
    })
    expect(toEngineEvent({ type: 'fail', reason: 'line-skipped', detail: '{bad' })).toEqual({
      type: 'error',
      message: ko.engineMain.lineSkipped('{bad')
    })
    expect(
      toEngineEvent({ type: 'fail', reason: 'unreadable', detail: 'codex JSON parse failed: x' })
    ).toEqual({
      type: 'error',
      message: `${ko.engineMain.unreadable}${DETAIL_MARK}codex JSON parse failed: x`
    })
    expect(toEngineEvent({ type: 'fail', reason: 'engine', detail: '' })).toEqual({
      type: 'error',
      message: layeredFailure(ko.engineMain.unknownError)
    })
  })
})
