// 창에 끌어다 놓은 파일 경로를 놓인 자리의 받는 칸으로 보낸다(플랜 s01).
// 웹뷰의 파일 객체에는 경로가 없다 — 경로는 Tauri 놓기 이벤트에만 있으니, 그 위치의 칸(`data-drop-zone`)에 DOM 이벤트로 건넨다
import { useEffect, useRef, type RefObject } from 'react'

export const DROP_ZONE_ATTR = 'data-drop-zone'
export const DROP_PATHS_EVENT = 'doki:drop-paths'
export type DropPathsDetail = { paths: string[] }

/** 화면 좌표(CSS px)에 놓인 경로를 그 자리 칸에 보낸다 — 받는 칸이 없으면 false(아무 칸에도 넣지 않는다) */
export const routeDrop = (paths: string[], point: { x: number; y: number }): boolean => {
  const zone = document.elementFromPoint(point.x, point.y)?.closest(`[${DROP_ZONE_ATTR}]`)
  if (!zone || paths.length === 0) return false
  zone.dispatchEvent(new CustomEvent<DropPathsDetail>(DROP_PATHS_EVENT, { detail: { paths } }))
  return true
}

/** 이 칸에 놓인 경로를 받는다 — 칸 요소에 `data-drop-zone` 을 단다 */
export const useDropPaths = (
  ref: RefObject<HTMLElement | null>,
  onPaths: (paths: string[]) => void
): void => {
  // 핸들러가 렌더마다 바뀌어도 구독은 하나 — 최신 핸들러만 부른다
  const latest = useRef(onPaths)
  useEffect(() => {
    latest.current = onPaths
  }, [onPaths])
  useEffect(() => {
    const el = ref.current
    if (!el) return
    const listener = (e: Event): void =>
      latest.current((e as CustomEvent<DropPathsDetail>).detail.paths)
    el.addEventListener(DROP_PATHS_EVENT, listener)
    return () => el.removeEventListener(DROP_PATHS_EVENT, listener)
  }, [ref])
}
