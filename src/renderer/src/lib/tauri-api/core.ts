// Tauri 판 어댑터 공용 — 백엔드 판별·이벤트 구독·부팅 값. 렌더러에서 @tauri-apps/api 를 부르는 곳은 이 폴더뿐이다.
import { listen } from '@tauri-apps/api/event'
import type { BootState } from '../../../../shared/ipc/bindings'

declare global {
  interface Window {
    /** Tauri 판 창을 만들 때 Rust 가 심는 첫 페인트 값(src-tauri state.rs boot_script) */
    __DOKI_BOOT__?: BootState
  }
}

/** Tauri webview 안인가 — Electron 판은 preload 가 window.api 를 이미 채운다 */
export const isTauri = (): boolean =>
  typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

/**
 * main 푸시 구독 — AppApi 의 on* 는 해제 함수를 바로 돌려줘야 한다. Tauri listen 은 비동기라
 * 등록이 끝나기 전에 해제되면 등록되는 즉시 푼다
 */
export const subscribe = <T>(event: string, listener: (payload: T) => void): (() => void) => {
  let stopped = false
  let unlisten: (() => void) | undefined
  listen<T>(event, (e) => {
    if (!stopped) listener(e.payload)
  })
    .then((fn) => {
      if (stopped) fn()
      else unlisten = fn
    })
    .catch((e: unknown) => console.error(`[tauri-api] listen ${event} failed`, e))
  return () => {
    stopped = true
    unlisten?.()
  }
}

export const bootState = (): BootState | undefined => window.__DOKI_BOOT__
