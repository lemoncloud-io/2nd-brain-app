// 보관함 미니앱 — 보관함에 담긴 빌드된 작은 앱(manifest + dist)을 따로 창에서 연다(Tauri 판 새 기능, 형식 = docs/mini-app-format.md).
// 채널이 없다: Electron 판은 미니앱을 열지 못하고 preload 가 빈 목록을 준다.

/** manifest 가 틀린 까닭 — Rust doki-miniapp ManifestProblem 과 같은 모양 */
export type MiniAppProblem =
  | { kind: 'missing' }
  | { kind: 'too-large' }
  | { kind: 'not-json'; detail: string }
  | { kind: 'version' }
  | { kind: 'bad-id' }
  | { kind: 'id-mismatch'; id: string }
  | { kind: 'bad-title' }
  | { kind: 'bad-entry' }
  | { kind: 'entry-missing' }
  | { kind: 'no-dist' }
  | { kind: 'unsupported-permission'; name: string }
  | { kind: 'not-inside' }

/** 목록의 한 줄 — 열 수 있는 앱, 또는 고장 난 앱과 그 까닭(한 앱이 틀려도 다른 앱은 그대로) */
export type MiniAppEntry =
  | { kind: 'ready'; id: string; title: string; entry: string }
  | { kind: 'broken'; folder: string; problem: MiniAppProblem }

export interface AppApiMiniApp {
  /** 열린 보관함의 미니앱 — 보관함이 없으면 빈 목록 */
  listMiniApps(): Promise<MiniAppEntry[]>
  /** 미니앱 창을 연다(이미 열려 있으면 앞으로) — 실패면 화면 문장을 담은 Error */
  openMiniApp(id: string): Promise<void>
}
