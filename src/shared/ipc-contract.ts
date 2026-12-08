import type { AppApiApp } from './ipc/app'
import type { AppApiChat } from './ipc/chat'
import type { AppApiClipIngest } from './ipc/clip-ingest'
import type { AppApiDiagnostics } from './ipc/diagnostics'
import type { AppApiEngine } from './ipc/engine'
import type { AppApiGithub } from './ipc/github'
import type { AppApiLaunch } from './ipc/launch'
import type { AppApiLint } from './ipc/lint'
import type { AppApiMiniApp } from './ipc/mini-app'
import type { AppApiPrReview } from './ipc/pr-review'
import type { AppApiReview } from './ipc/review'
import type { AppApiSettings } from './ipc/settings'
import type { AppApiSync } from './ipc/sync'
import type { AppApiVault } from './ipc/vault'
import type { AppApiWeb } from './ipc/web'
import type { AppApiWiki } from './ipc/wiki'

export * from './ipc/app'
export * from './ipc/chat'
export * from './ipc/clip-ingest'
export * from './ipc/diagnostics'
export * from './ipc/engine'
export * from './ipc/github'
export * from './ipc/launch'
export * from './ipc/lint'
export * from './ipc/mini-app'
export * from './ipc/pr-review'
export * from './ipc/review'
export * from './ipc/settings'
export * from './ipc/sync'
export * from './ipc/vault'
export * from './ipc/web'
export * from './ipc/wiki'
export type { ThemeSetting } from './theme'

/**
 * 렌더러가 보는 계약 — 화면은 `window.api` 만 쓴다. 구현은 lib/tauri-api 어댑터(`createTauriApi`)가 맡고,
 * 이 타입에 `satisfies` 로 맞춘다. 생성 바인딩(shared/ipc/bindings.ts)에서 파생하지 않는다 — 어댑터는 Rust 의
 * 실패 종류(kind)를 화면 문장으로 바꾸는 층이라 두 타입의 모양이 같지 않다.
 */
export type AppApi = AppApiApp &
  AppApiEngine &
  AppApiVault &
  AppApiSync &
  AppApiGithub &
  AppApiClipIngest &
  AppApiReview &
  AppApiWiki &
  AppApiChat &
  AppApiLint &
  AppApiSettings &
  AppApiWeb &
  AppApiDiagnostics &
  AppApiMiniApp &
  AppApiLaunch &
  AppApiPrReview
