// window.api 를 어댑터로 채운다 — main.tsx 가 무엇보다 먼저 import 한다. 렌더러의 백엔드는 Tauri 하나다
import { createTauriApi } from './index'

window.api = createTauriApi()
