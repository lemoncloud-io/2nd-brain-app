// window.api 를 어댑터로 채운다 — 아래 어느 모듈보다 먼저
import './lib/tauri-api/install'
import './assets/main.css'

import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import App from './App'
import { showLanguage } from './lib/i18n'
import { installErrorReporting } from './lib/report-error'
import { AppErrorBoundary } from './components/app-error-boundary'

// 배포본에는 DevTools 가 없다 — 잡히지 않은 오류를 main 기록으로 보낸다. 다른 무엇보다 먼저
installErrorReporting()

// 첫 페인트 깜빡임 방지 — 렌더 전에 초기 테마를 적용한다(부팅 인자 — Rust 가 창을 만들 때 심는다)
document.documentElement.classList.toggle('dark', window.api.initialTheme() === 'dark')
// 언어도 렌더 전에 — 부팅 인자는 창을 띄운 때 값이라 reload 뒤에는 저장된 값으로 한 번 더 맞춘다.
// 다른 창에서 바꾼 것도 받는다
const bootLanguage = showLanguage(window.api.initialLanguage())
  // 사전을 못 받으면 한국어로라도 띄운다
  .catch((e: unknown) => console.warn('[i18n] dictionary failed — showing Korean', e))
void bootLanguage
  .then(() => window.api.getLanguage())
  .then((language) => showLanguage(language))
  // 못 읽으면 부팅 인자의 언어 그대로 둔다 — 첫 페인트에 이미 걸렸다. 다른 창에서 바꾼 뒤의 reload 면 옛 언어일 수 있어 남긴다
  .catch((e: unknown) => console.warn('[i18n] getLanguage failed — keeping boot language', e))
window.api.onLanguageChanged((language) => {
  showLanguage(language).catch((e: unknown) => console.warn('[i18n] dictionary failed', e))
})

// 개발 빌드에서 VITE_DOKI_GRAPH_PERF 를 주고 띄우면 3D 그래프 성능 탐침이 돈다 — 배포본에는 없다
if (import.meta.env.DEV && import.meta.env['VITE_DOKI_GRAPH_PERF'])
  void import('./lib/graph-perf-probe')

// 첫 글자가 다른 언어로 번쩍이지 않게 사전이 온 뒤 그린다(한국어는 이미 있다)
void bootLanguage.then(() =>
  createRoot(document.getElementById('root')!).render(
    <StrictMode>
      <AppErrorBoundary>
        <App />
      </AppErrorBoundary>
    </StrictMode>
  )
)
