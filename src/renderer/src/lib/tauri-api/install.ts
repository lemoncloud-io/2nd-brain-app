// 백엔드 선택 — Tauri webview 면 window.api 를 어댑터로 채운다. main.tsx 가 무엇보다 먼저 import 한다
import { createTauriApi, isTauri } from './index'

if (isTauri()) window.api = createTauriApi()
