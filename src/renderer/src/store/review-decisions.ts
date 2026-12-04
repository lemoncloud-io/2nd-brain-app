// 승인 화면의 고르기 — 가운데 목록과 옆 칸의 읽는 페이지가 같은 결정을 보고 바꾼다.
// 목록은 승인 화면이 싣는다. 넣을 초안이 없으면 비어 있어 옆 칸에는 단추가 없다.
import { create } from 'zustand'
import type { ReviewListing } from '../../../shared/ipc-contract'

export interface ReviewDecisions {
  pages: ReviewListing['pages']
  rejected: ReadonlySet<string>
  /** 넣기·되돌리기가 도는 동안 — 고르기를 잠근다 */
  busy: boolean
  setRejected: (next: (prev: ReadonlySet<string>) => ReadonlySet<string>) => void
  /** 양방향 단추 — 체크 해제가 거절이 되는 반전 모델을 쓰지 않는다 */
  decide: (path: string, approved: boolean) => void
}

export const useReviewDecisions = create<ReviewDecisions>((set) => ({
  pages: [],
  rejected: new Set(),
  busy: false,
  setRejected: (next) => set((s) => ({ rejected: next(s.rejected) })),
  decide: (path, approved) =>
    set((s) => {
      if (s.rejected.has(path) === !approved) return s
      const rejected = new Set(s.rejected)
      if (approved) rejected.delete(path)
      else rejected.add(path)
      return { rejected }
    })
}))
