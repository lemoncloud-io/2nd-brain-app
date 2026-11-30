// 웹 e2e 입구 — 가짜 백엔드(mockIPC)를 먼저 깔고 렌더러를 불러온다. 렌더러 main.tsx 는 __TAURI_INTERNALS__ 를 보고
// Tauri 어댑터를 window.api 로 채우므로, 그보다 먼저 깔아야 한다(정적 import 는 끌어올려지니 동적 import).
import { installFakeBackend } from './fake-backend'

installFakeBackend(new URLSearchParams(location.search))
await import('../../src/renderer/src/main')
