// 앱·설정 도메인 어댑터 — 생성 바인딩을 AppApi 모양으로 잇는다(satisfies 가 이름·인자·반환을 본다)
import type { AppApi } from '../../../../shared/ipc-contract'
import { commands } from '../../../../shared/ipc/bindings'
import { APP_EVENTS } from './events'
import { normalizeLanguage, type Language } from '../../../../shared/language'
import { bootState, subscribe } from './core'

export const appApi = {
  getAppInfo: () => commands.appGetInfo(),
  setEditorDirty: (dirty) => commands.appSetEditorDirty(dirty),
  onCloseBlocked: (listener) =>
    subscribe<{ action: 'close' | 'quit' }>(APP_EVENTS.closeBlocked, (payload) =>
      listener(payload.action)
    ),
  setTheme: (theme) => commands.settingsSetTheme(theme),
  getLanguage: () => commands.settingsGetLanguage(),
  setLanguage: (language) => commands.settingsSetLanguage(language),
  onLanguageChanged: (listener) => subscribe<Language>(APP_EVENTS.languageChanged, listener),
  getUiPrefs: () => commands.settingsGetUiPrefs(),
  setUiPrefs: (prefs) => commands.settingsSetUiPrefs(prefs),
  initialTheme: () => (bootState()?.theme === 'dark' ? 'dark' : 'light'),
  initialLanguage: () => normalizeLanguage(bootState()?.language)
} satisfies Pick<
  AppApi,
  | 'getAppInfo'
  | 'setEditorDirty'
  | 'onCloseBlocked'
  | 'setTheme'
  | 'getLanguage'
  | 'setLanguage'
  | 'onLanguageChanged'
  | 'getUiPrefs'
  | 'setUiPrefs'
  | 'initialTheme'
  | 'initialLanguage'
>

export const settingsApi = {
  getOnboardingPurpose: () => commands.settingsGetOnboardingPurpose(),
  setOnboardingPurpose: (text) => commands.settingsSetOnboardingPurpose(text)
} satisfies Pick<AppApi, 'getOnboardingPurpose' | 'setOnboardingPurpose'>
