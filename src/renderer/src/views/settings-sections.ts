// 설정 대화상자 왼쪽 목록의 절 — 본문(settings-view.tsx)의 절 순서와 같게 둔다
import { AI_SECTION, CHAT_SECTION, GITHUB_SECTION, VAULT_SECTION } from '../lib/reveal-settings'
import { isTauri } from '../lib/tauri-api'
import { useT } from '../lib/i18n'

/** 왼쪽 목록의 절 — 아래 절 순서와 같게 둔다(열 개 남짓한 절이 한 장에 이어져 원하는 곳을 스크롤로만 찾았다, 2026-12-07) */
export const useSettingsSections = (): { id: string; label: string }[] => {
  const t = useT()
  return [
    { id: 'settings-ai-connect', label: t.settings.aiConnect },
    { id: AI_SECTION, label: t.settings.ai.title },
    { id: CHAT_SECTION, label: t.settings.chat.title },
    { id: VAULT_SECTION, label: t.vaultSettings.title },
    ...(isTauri() ? [{ id: 'settings-mcp', label: t.mcp.connect.title }] : []),
    { id: GITHUB_SECTION, label: t.settings.teamRepo },
    { id: 'settings-appearance', label: t.appearance.title },
    { id: 'settings-update', label: t.settings.update.title },
    { id: 'settings-advanced', label: t.settings.advanced.title }
  ]
}
