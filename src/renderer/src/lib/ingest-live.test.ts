import { describe, expect, it } from 'vitest'
import type { EngineEvent } from '../../../shared/ipc-contract'
import { EMPTY_LIVE, nextLive, type LiveDraft } from './ingest-live'

const run = (events: EngineEvent[], from: LiveDraft = EMPTY_LIVE): LiveDraft =>
  events.reduce(nextLive, from)

const progress = (state: 'writing' | 'done'): EngineEvent => ({
  type: 'phase',
  label: '초안',
  progress: {
    done: state === 'done' ? 1 : 0,
    total: 1,
    pages: 0,
    sources: [{ name: 'a.md', title: 'a', state, pages: [] }]
  }
})

describe('nextLive', () => {
  it('joins pieces as they come and swaps them for the finished block without doubling', () => {
    const growing = run([
      { type: 'text-delta', text: '@@ wiki/a' },
      { type: 'text-delta', text: '.md\n# 가' }
    ])
    expect(growing.pieces).toEqual([{ kind: 'text', text: '@@ wiki/a.md\n# 가' }])
    const done = run([{ type: 'text', text: '@@ wiki/a.md\n# 가' }], growing)
    expect(done.pieces).toEqual([{ kind: 'text', text: '@@ wiki/a.md\n# 가' }])
  })

  it('keeps the thinking and the answer of one call apart', () => {
    const live = run([
      { type: 'thinking-delta', text: '읽어 ' },
      { type: 'thinking-delta', text: '보자' },
      { type: 'thinking', text: '읽어 보자' },
      { type: 'text-delta', text: '# 가' }
    ])
    expect(live.pieces).toEqual([
      { kind: 'thinking', text: '읽어 보자' },
      { kind: 'text', text: '# 가' }
    ])
  })

  it('starts over when the next call writes, not before', () => {
    const first = run([progress('writing'), { type: 'text', text: '첫 자료 글' }, progress('done')])
    // 조각 없는 엔진(Codex)의 답은 자료가 끝나도 다음 글이 올 때까지 남는다
    expect(first.pieces).toEqual([{ kind: 'text', text: '첫 자료 글' }])
    const second = run([progress('writing'), { type: 'text-delta', text: '둘째' }], first)
    expect(second.pieces).toEqual([{ kind: 'text', text: '둘째' }])
    // 다시 쓰기는 진행 이벤트 없이 온다 — 답 블록이 끝난 뒤의 조각은 새 글이다
    const retry = run(
      [
        { type: 'text', text: '둘째 글' },
        { type: 'text-delta', text: '다시' }
      ],
      second
    )
    expect(retry.pieces).toEqual([{ kind: 'text', text: '다시' }])
  })

  it('ignores events that are not writing', () => {
    const live = run([{ type: 'text-delta', text: '가' }])
    expect(
      run(
        [
          { type: 'tool', name: 'Read', target: 'a.md' },
          { type: 'error', message: 'boom' },
          { type: 'phase', label: '정리' }
        ],
        live
      )
    ).toBe(live)
  })
})
