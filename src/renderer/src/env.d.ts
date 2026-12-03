/// <reference types="vite/client" />

import type { AppApi } from '../../shared/ipc-contract'

declare global {
  interface Window {
    /** 렌더러가 보는 백엔드 — lib/tauri-api/install.ts 가 main.tsx 맨 앞에서 채운다 */
    api: AppApi
  }
}
