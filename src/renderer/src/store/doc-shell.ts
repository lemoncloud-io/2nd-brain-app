// 문서 머리가 셸에 거는 일 — 미리보기(양옆 칸 숨김)와 트리에 시키는 일(이름 바꾸기·새 노트·휴지통).
// 계산은 `lib/preview-mode.ts` 가 한다. 사이드바 접힘은 App 의 상태라 여기서 건드리지 않는다.
import type { StateCreator } from 'zustand'
import { restoredChat, type Preview } from '../lib/preview-mode'
import { chatFloats } from '../components/layout/shell-fit'
import type { WorkbenchState } from './workbench'

/** 트리가 받아 하는 일 — 이름 바꾸기·새 노트·휴지통의 상태는 파일 트리(file-tree.tsx)가 한 벌만 든다 */
export type TreeRequest = { kind: 'rename' | 'newNote' | 'trash'; rel: string }

export interface DocShellSlice {
  /** 미리보기 중이면 들어가기 전 값, 아니면 null */
  preview: Preview | null
  /** 미리보기로 들어간다 — 문서 화면에서만. 채팅 칸을 닫고 사이드바는 App 이 가린다 */
  enterPreview: () => void
  /** 미리보기를 나온다 — 채팅 칸은 들어가기 전 값으로(`restoredChat` — 뜨는 좁은 창이면 접힌 채), `chat` 을 주면 그 값으로(미리보기 중에 열린 칸을 닫지 않는다) */
  leavePreview: (chat?: boolean) => void
  /**
   * 파일 트리에 시키는 일 — 요청이 올 때마다 새 객체라 같은 일을 또 시켜도 닫힌다.
   * 트리가 받아 하고(구독), App 이 접힌 사이드바를 펴며, 미리보기 중이면 먼저 나온다
   */
  treeRequest: TreeRequest | null
  requestTree: (kind: TreeRequest['kind'], rel: string) => void
}

export const createDocShellSlice: StateCreator<WorkbenchState, [], [], DocShellSlice> = (
  set,
  get
) => ({
  preview: null,
  enterPreview: () => {
    const { view, preview, chatOpen } = get()
    if (view !== 'doc' || preview !== null) return
    set({ preview: { chat: chatOpen }, chatOpen: false })
  },
  leavePreview: (chat) => {
    const { preview } = get()
    if (preview === null) return
    set({ preview: null, chatOpen: chat ?? restoredChat(preview, chatFloats(window.innerWidth)) })
  },
  treeRequest: null,
  requestTree: (kind, rel) => {
    // 이름 칸·확인 창은 파일 칸의 트리에 선다 — 태그 칸이 보이고 있으면 파일 칸으로 돌린다
    get().leavePreview()
    set({ treeRequest: { kind, rel }, sidebarPane: 'files' })
  }
})
