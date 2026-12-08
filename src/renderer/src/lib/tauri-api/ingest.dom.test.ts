// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { messages } from '../../../../shared/i18n'
import { toEngineEvent } from './engine'
import { createTauriApi } from './index'
import { ingestFailureText } from './ingest'

const ko = messages('ko')
type Reply = (args: Record<string, unknown>) => unknown

describe('Tauri 위키화 어댑터', () => {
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

  it('시작 — 팀 받기 건너뛰기를 넘기고 성공은 그대로, 실패·취소는 사전 문장', async () => {
    const seen: unknown[] = []
    replies['ingest_start'] = (args) => {
      seen.push(args.skipSync)
      return { status: 'succeeded', branch: 'app/ingest-2026-11-30' }
    }
    const api = createTauriApi()
    expect(await api.startIngest()).toEqual({
      status: 'succeeded',
      branch: 'app/ingest-2026-11-30'
    })
    await api.startIngest({ skipSync: true })
    expect(seen).toEqual([null, true])

    replies['ingest_start'] = () => ({ status: 'canceled', rewound: true })
    expect(await api.startIngest()).toEqual({
      status: 'canceled',
      reason: `${ko.ingestMain.canceled}${ko.ingestMain.canceledTail}`
    })
    replies['ingest_start'] = () => ({ status: 'canceled', rewound: false })
    expect(await api.startIngest()).toEqual({
      status: 'canceled',
      reason: `${ko.ingestMain.canceled}${ko.ingestMain.stranded}`
    })
    replies['ingest_start'] = () => ({
      status: 'failed',
      reason: { kind: 'busy', holder: 'finalize' }
    })
    expect(await api.startIngest()).toEqual({
      status: 'failed',
      reason: ko.vaultMain.busyFinalize
    })
  })

  it('sync-needed — 위키화 전 팀 받기 실패는 받지 못한 이유 문장으로', async () => {
    const api = createTauriApi()
    replies['ingest_start'] = () => ({ status: 'sync-needed', reason: { kind: 'fetch-timeout' } })
    expect(await api.startIngest()).toEqual({
      status: 'sync-needed',
      reason: ko.syncMain.fetchTimeout
    })
    replies['ingest_start'] = () => ({
      status: 'sync-needed',
      reason: { kind: 'fetch-failed', detail: ' — 원격 없음' }
    })
    expect(await api.startIngest()).toEqual({
      status: 'sync-needed',
      reason: `${ko.syncMain.fetchFailed} — 원격 없음`
    })
  })

  it('실패 종류 → 옛 판 main 이 내던 문장', () => {
    const t = ko
    expect(ingestFailureText({ kind: 'no-vault' })).toBe(t.common.noVault)
    expect(ingestFailureText({ kind: 'read-only-folder' })).toBe(t.vaultMain.readOnlyFolder)
    expect(ingestFailureText({ kind: 'busy', holder: 'ingest' })).toBe(t.vaultMain.busyIngest)
    expect(ingestFailureText({ kind: 'busy', holder: 'note' })).toBe(t.vaultMain.busyNote)
    expect(
      ingestFailureText({ kind: 'cli', code: 'cli-not-installed', detail: 'Claude Code' })
    ).toBe(t.engineMain.cli.notInstalled('Claude Code'))
    expect(ingestFailureText({ kind: 'cli', code: 'login-needed', detail: 'Codex' })).toBe(
      t.engineMain.loginNeeded('Codex')
    )
    expect(ingestFailureText({ kind: 'no-default-branch' })).toBe(t.mainErrors.noDefaultBranch)
    expect(ingestFailureText({ kind: 'draft-pending' })).toBe(
      t.mainErrors.draftPending(t.mainErrors.thenDraft)
    )
    expect(ingestFailureText({ kind: 'team-pending' })).toBe(
      t.mainErrors.teamPending(t.mainErrors.thenDraft)
    )
    expect(ingestFailureText({ kind: 'nothing-queued' })).toBe(t.engineMain.draft.nothingQueued)
    expect(ingestFailureText({ kind: 'save-before-failed' })).toBe(t.ingestMain.saveBeforeFailed)
    expect(ingestFailureText({ kind: 'prepare-stopped' })).toBe(t.ingestMain.prepareStopped)
    expect(ingestFailureText({ kind: 'wiki-moved', defaultBranch: 'main' })).toBe(
      t.engineMain.draft.wikiMoved
    )
    expect(ingestFailureText({ kind: 'not-collected' })).toBe(t.engineMain.draft.notCollected)
    expect(ingestFailureText({ kind: 'no-pages' })).toBe(t.engineMain.draft.noPages)
    expect(ingestFailureText({ kind: 'leftover', names: ['a.md', 'b.md'] })).toBe(
      t.engineMain.draft.leftover('a.md, b.md')
    )
    expect(ingestFailureText({ kind: 'none-written', count: 2, rewound: true })).toBe(
      `${t.ingestMain.noneWritten(2)}${t.ingestMain.againTail}`
    )
    expect(ingestFailureText({ kind: 'none-written', count: 2, rewound: false })).toBe(
      `${t.ingestMain.noneWritten(2)}${t.ingestMain.stranded}`
    )
    expect(ingestFailureText({ kind: 'all-overlap', rewound: true })).toBe(t.ingestMain.allOverlap)
    expect(ingestFailureText({ kind: 'all-overlap', rewound: false })).toBe(
      `${t.ingestMain.allOverlap}${t.ingestMain.stranded}`
    )
    expect(ingestFailureText({ kind: 'error', detail: 'disk full', stranded: false })).toBe(
      'disk full'
    )
    expect(ingestFailureText({ kind: 'error', detail: 'disk full', stranded: true })).toBe(
      `disk full${t.ingestMain.stranded}`
    )
  })

  it('기록 — 시각이 빠진 칸은 0 으로', async () => {
    const item = { clippingName: 'a.md', rawName: 'a.md', sha: 'x', status: 'done', attempts: 1 }
    replies['ingest_queue'] = () => [
      { ...item, updatedAt: 5 },
      { ...item, updatedAt: null }
    ]
    expect(await createTauriApi().getIngestQueue()).toEqual([
      { ...item, updatedAt: 5 },
      { ...item, updatedAt: 0 }
    ])
  })
})

describe('단계 이벤트 변환', () => {
  it('단계 → 사전 이름, 진행 수는 있을 때만', () => {
    expect(toEngineEvent({ type: 'phase', phase: 'engine', progress: null })).toEqual({
      type: 'phase',
      label: ko.ingestMain.phaseEngine
    })
    expect(
      toEngineEvent({
        type: 'phase',
        phase: 'draft',
        progress: { done: 1, total: 3, pages: 2, sources: [] }
      })
    ).toEqual({
      type: 'phase',
      label: ko.ingestMain.phaseDraft,
      progress: { done: 1, total: 3, pages: 2, sources: [] }
    })
    for (const [phase, label] of [
      ['sync', ko.ingestMain.phaseSync],
      ['write', ko.ingestMain.phaseWrite],
      ['assemble', ko.ingestMain.phaseAssemble]
    ] as const) {
      expect(toEngineEvent({ type: 'phase', phase, progress: null })).toEqual({
        type: 'phase',
        label
      })
    }
  })
})
