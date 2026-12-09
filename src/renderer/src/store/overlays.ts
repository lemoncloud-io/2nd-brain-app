// 팔레트·찾기·지식 관리 진입 — 작은 신호들. 중앙 이동은 document 슬라이스가 맡는다.
import type { StateCreator } from 'zustand'
import type { WorkbenchState } from './workbench'
import type { ViewId } from './views'

/** 지식 관리 한 페이지 안의 구역 — 매일 쓰지 않는 것을 한곳에 모았다 */
export type KnowledgeSection =
  'sources' | 'lint' | 'review' | 'graph' | 'search' | 'apps' | 'requests'

export interface OverlaySlice {
  /** 지식 관리에서 열린 구역 */
  knowledgeSection: KnowledgeSection
  /** 지식 관리의 그 구역을 연다 */
  openKnowledge: (section: KnowledgeSection) => void
  /** ⌘K 팔레트(`components/palette.tsx`) — 문서 찾기가 기본, 입력이 `>` 로 시작하면 명령(표는 `lib/commands.ts`) */
  paletteOpen: boolean
  /** 열릴 때 입력칸에 미리 채우는 글자 — ⌘K 는 '', ⌘P 는 '>' */
  paletteSeed: string
  openPalette: (seed: string) => void
  /** 리더 찾기 띠(⌘F)가 열린 페이지 — 다른 페이지로 가면 저절로 접힌다. 편집기는 CodeMirror 가 제 패널을 연다 */
  findFor: string | null
  setFindFor: (rel: string | null) => void
  setPaletteOpen: (open: boolean) => void
  /** ⌘K 의 "본문에서 찾기" — 검색 뷰가 이 질의를 받아 바로 찾는다(`at` 이 바뀔 때마다) */
  searchRequest: { query: string; at: number } | null
  searchText: (query: string) => void
  /** 시작하기를 어디서 열었는지 — 설정에서 다시 보기했을 때만 돌아가는 단추가 있다 */
  startFrom: 'settings' | null
  setStartFrom: (from: 'settings' | null) => void
  /** 시작하기를 열기 전에 보던 화면 — 돌아가기가 그 화면으로 돌아온다(설정 대화상자는 그 위에 다시 연다) */
  startReturn: ViewId
  /** 설정의 "처음 안내 다시 보기" — 돌아올 길을 남기고 시작하기로 간다(설정 대화상자는 닫는다) */
  reopenStart: () => void
  /** 설정 대화상자(`components/settings-dialog.tsx`) — 셸 위에 뜬다. 보던 화면(view)은 그대로다 */
  settingsOpen: boolean
  /** 열면서 내려갈 묶음 id(`lib/reveal-settings.ts`) — 대화상자가 받아 스크롤하고 비운다. 없으면 맨 위 */
  settingsSection: string | null
  /** 설정 대화상자를 연다 — 이미 열려 있으면 묶음만 옮긴다. 레일·로고 메뉴·⌘,·깊은 링크가 모두 이 하나를 부른다 */
  openSettings: (section?: string) => void
  closeSettings: () => void
  /** 대화상자가 묶음으로 내려간 뒤 요청을 비운다 */
  clearSettingsSection: () => void
  /** 소개 투어 대화상자(`components/tour.tsx`) — 사용 안내·사이드바 알약에서 열고, 첫 준비를 마친 뒤 한 번 저절로 열린다 */
  tourOpen: boolean
  setTourOpen: (open: boolean) => void
}

export const createOverlaySlice: StateCreator<WorkbenchState, [], [], OverlaySlice> = (
  set,
  get
) => ({
  knowledgeSection: 'sources',
  openKnowledge: (knowledgeSection) => {
    set({ knowledgeSection })
    get().setView('knowledge')
  },
  paletteOpen: false,
  paletteSeed: '',
  openPalette: (paletteSeed) => set({ paletteOpen: true, paletteSeed }),
  findFor: null,
  setFindFor: (findFor) => set({ findFor }),
  // 닫으면 미리 채울 글자도 지운다 — 다음에 열 때 직전 모드가 남지 않게
  setPaletteOpen: (paletteOpen) =>
    set(paletteOpen ? { paletteOpen } : { paletteOpen, paletteSeed: '' }),
  searchRequest: null,
  searchText: (query) => {
    set({ searchRequest: { query, at: Date.now() } })
    get().openKnowledge('search')
  },
  startFrom: null,
  setStartFrom: (startFrom) => set({ startFrom }),
  startReturn: 'doc',
  reopenStart: () => {
    const before = get().view
    set({
      startFrom: 'settings',
      startReturn: before === 'start' ? 'doc' : before,
      settingsOpen: false,
      settingsSection: null
    })
    get().setView('start')
  },
  settingsOpen: false,
  settingsSection: null,
  openSettings: (section) => set({ settingsOpen: true, settingsSection: section ?? null }),
  closeSettings: () => set({ settingsOpen: false, settingsSection: null }),
  clearSettingsSection: () => set({ settingsSection: null }),
  tourOpen: false,
  setTourOpen: (tourOpen) => set({ tourOpen })
})
