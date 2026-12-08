// Rust 가 렌더러로 보내는 푸시 이름 — src-tauri/src/lib.rs `events` 와 같은 문자열이다(어긋나면 푸시가 조용히 안 온다).
// 어댑터가 `subscribe()` 에 넘기는 것만 둔다.
export const APP_EVENTS = {
  updateChanged: 'app:update-changed',
  closeBlocked: 'app:close-blocked',
  languageChanged: 'app:language-changed',
  wikiChanged: 'wiki:changed',
  installEvent: 'engine:install-event',
  ingestEvent: 'ingest:event',
  activityChanged: 'activity:changed',
  chatEvent: 'chat:event',
  lintAiEvent: 'lint:ai-event',
  launchEvent: 'launch:event'
} as const
