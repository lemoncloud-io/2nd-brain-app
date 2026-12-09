// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { LaunchEvent } from '../../../../shared/ipc-contract'
import { launchProblemText } from '../../lib/tauri-api/launch'
import { useLaunchers } from './use-launchers'

const event = (over: Partial<LaunchEvent>): LaunchEvent => ({
  requestId: 1,
  phase: 'confirm',
  origin: 'button',
  id: 'viewer',
  title: 'Vault viewer',
  command: ['node', 'start.js'],
  cwd: 'tools/viewer',
  url: null,
  problem: null,
  problemText: null,
  detail: null,
  alreadyRunning: false,
  elapsedMs: 0,
  ...over
})

describe('launch steps', () => {
  const openToolWindow = vi.fn<(url: string, title: string) => Promise<void>>()
  beforeEach(() => {
    useLaunchers.setState({ asks: [], starting: [], failed: null, items: [] })
    openToolWindow.mockResolvedValue(undefined)
    window.api = { openToolWindow } as unknown as typeof window.api
  })
  afterEach(() => openToolWindow.mockReset())

  it('asks, shows the start, then opens the tool window and clears an old failure', () => {
    const take = useLaunchers.getState().take
    take(event({ requestId: 7, phase: 'failed', problem: 'exited', problemText: 'x' }))
    take(event({ phase: 'confirm' }))
    expect(useLaunchers.getState().asks.map((e) => e.requestId)).toEqual([1])
    useLaunchers.getState().answered(1)
    take(event({ phase: 'starting' }))
    expect(useLaunchers.getState().asks).toEqual([])
    expect(useLaunchers.getState().starting).toHaveLength(1)
    take(event({ phase: 'ready', url: 'http://127.0.0.1:8778/' }))
    expect(useLaunchers.getState().starting).toEqual([])
    expect(useLaunchers.getState().failed).toBeNull()
    expect(openToolWindow).toHaveBeenCalledWith('http://127.0.0.1:8778/', 'Vault viewer')
  })

  it('a failure replaces the start and a withdrawn question leaves the queue', () => {
    const take = useLaunchers.getState().take
    take(event({ requestId: 2, phase: 'confirm' }))
    take(event({ requestId: 2, phase: 'declined' }))
    expect(useLaunchers.getState().asks).toEqual([])
    take(event({ requestId: 3, phase: 'starting' }))
    take(event({ requestId: 3, phase: 'failed', problem: 'timeout' }))
    expect(useLaunchers.getState().starting).toEqual([])
    expect(useLaunchers.getState().failed?.problem).toBe('timeout')
    expect(openToolWindow).not.toHaveBeenCalled()
  })

  it('turns failure kinds into dictionary sentences and unknown kinds into the fallback', () => {
    expect(launchProblemText('programMissing')).toContain('Node.js')
    expect(launchProblemText('outsideVault')).toBe(launchProblemText('other'))
    expect(launchProblemText('nope')).toBe(launchProblemText('other'))
  })
})
