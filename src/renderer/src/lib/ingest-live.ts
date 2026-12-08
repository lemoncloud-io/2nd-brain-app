// 위키 초안의 "AI가 지금 쓰는 글" — 엔진 이벤트를 하나씩 받아 지금 호출의 글을 만든다.
// 조각(text-delta·thinking-delta)은 Claude·pi 만 흘리고, 같은 글이 블록 끝에 text·thinking 으로 한 번 더 온다.
// 조각이 없는 엔진(Codex)은 블록 끝의 text 만 온다 — 그때도 같은 자리에 보인다.
import type { EngineEvent } from '../../../shared/ipc-contract'

/** 지금 호출의 글 한 덩어리 — 생각과 답을 나눠 보인다 */
export type LivePiece = { kind: 'text' | 'thinking'; text: string }

/**
 * pieces = 지금 호출의 덩어리 · open = 조각을 더 받는 마지막 덩어리의 종류 ·
 * stale = 다음 글이 오면 새 호출이다(자료 진행이 바뀌었거나 답 블록이 끝났다). 비우기는 새 글이 올 때 한다 —
 * 진행이 바뀌자마자 비우면 조각 없는 엔진의 답이 오자마자 사라진다
 */
export type LiveDraft = { pieces: LivePiece[]; open: LivePiece['kind'] | null; stale: boolean }

export const EMPTY_LIVE: LiveDraft = { pieces: [], open: null, stale: false }

const pieceKind = (
  type: 'text' | 'thinking' | 'text-delta' | 'thinking-delta'
): LivePiece['kind'] => (type === 'text' || type === 'text-delta' ? 'text' : 'thinking')

export const nextLive = (live: LiveDraft, event: EngineEvent): LiveDraft => {
  switch (event.type) {
    case 'phase':
      return event.progress ? { ...live, stale: true } : live
    case 'text-delta':
    case 'thinking-delta': {
      const kind = pieceKind(event.type)
      const pieces = live.stale ? [] : live.pieces
      const last = pieces.at(-1)
      if (live.open === kind && !live.stale && last) {
        return {
          pieces: [...pieces.slice(0, -1), { kind, text: last.text + event.text }],
          open: kind,
          stale: false
        }
      }
      return { pieces: [...pieces, { kind, text: event.text }], open: kind, stale: false }
    }
    case 'text':
    case 'thinking': {
      const kind = pieceKind(event.type)
      const pieces = live.stale ? [] : live.pieces
      // 조각으로 쌓던 덩어리는 블록 끝의 글로 바꾼다 — 같은 글이 두 번 보이지 않게
      const kept = live.open === kind && !live.stale ? pieces.slice(0, -1) : pieces
      // 답 블록이 끝나면 이 호출은 끝났다 — 다음 글은 다음 자료나 다시 쓰기다
      return { pieces: [...kept, { kind, text: event.text }], open: null, stale: kind === 'text' }
    }
    default:
      return live
  }
}
