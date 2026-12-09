// 보관함 선언 도구 — 목록(입력칸 매칭·채팅 칸 문)과 열기 단계 상태. 단계 이벤트는 앱이 켜질 때부터 여기서 받고
// (첫 묶음), 확인 대화상자·진행 카드(launch-host)는 처음 쓸 때 받는다. 준비되면 여기서 도구 창을 연다
import { useEffect } from 'react'
import { create } from 'zustand'
import type { LaunchEvent, LaunchItem } from '../../../../shared/ipc-contract'
import { useWorkbench } from '../../store/workbench'

interface LaunchState {
  items: LaunchItem[]
  /** 답을 기다리는 확인 — 앞의 것부터 묻는다 */
  asks: LaunchEvent[]
  /** 켜는 중 — 받은 시각(경과 표시) */
  starting: { event: LaunchEvent; since: number }[]
  failed: LaunchEvent | null
  load: () => void
  take: (event: LaunchEvent) => void
  /** 확인에 답했다 — 대화상자에서 뺀다 */
  answered: (requestId: number) => void
  dismiss: () => void
}

// 목록 요청 순번 — 늦게 온 옛 답(바뀌기 전 보관함)이 새 답을 덮지 않게
let loads = 0

export const useLaunchers = create<LaunchState>((set) => ({
  items: [],
  asks: [],
  starting: [],
  failed: null,
  load: () => {
    const mine = ++loads
    window.api
      .listLaunchers()
      .then((items) => {
        if (mine === loads) set({ items })
      })
      // 못 읽으면 지난 목록을 둔다 — 잠깐의 실패로 채팅 칸 문이 닫혔다 열리지 않게
      .catch(() => undefined)
  },
  take: (event) => {
    set((s) => ({
      asks: [
        ...s.asks.filter((e) => e.requestId !== event.requestId),
        ...(event.phase === 'confirm' ? [event] : [])
      ],
      starting: [
        ...s.starting.filter((e) => e.event.requestId !== event.requestId),
        ...(event.phase === 'starting' ? [{ event, since: Date.now() }] : [])
      ],
      // 새로 열린 도구가 있으면 지난 실패 카드는 내린다 — 카드는 하나만 띄운다
      failed: event.phase === 'failed' ? event : event.phase === 'ready' ? null : s.failed
    }))
    if (event.phase === 'ready' && event.url !== null)
      // 창을 못 띄웠으면 실패 카드로 — 도구는 떠 있으니 다시 열면 창만 연다
      window.api.openToolWindow(event.url, event.title).catch((err: unknown) =>
        set({
          failed: {
            ...event,
            phase: 'failed',
            problemText: err instanceof Error ? err.message : String(err)
          }
        })
      )
  },
  answered: (requestId) => set((s) => ({ asks: s.asks.filter((e) => e.requestId !== requestId) })),
  dismiss: () => set({ failed: null })
}))

/** Doki 가 켤 수 있는 도구가 하나라도 있나 */
export const useHasRunnableLauncher = (): boolean =>
  useLaunchers((s) => s.items.some((item) => item.runnable))

/** 화면에 띄울 것이 있나 — 있을 때만 확인 대화상자·진행 카드를 받는다 */
export const useLaunchActive = (): boolean =>
  useLaunchers((s) => s.asks.length > 0 || s.starting.length > 0 || s.failed !== null)

/** 앱 셸에서 한 번 — 단계 이벤트를 받고, 보관함·파일이 바뀌면(등록부를 받아 옴) 목록을 다시 읽는다 */
export const useLaunchEvents = (): void => {
  const tree = useWorkbench((s) => s.tree)
  useEffect(() => window.api.onLaunchEvent((event) => useLaunchers.getState().take(event)), [])
  useEffect(() => {
    useLaunchers.getState().load()
  }, [tree])
}
