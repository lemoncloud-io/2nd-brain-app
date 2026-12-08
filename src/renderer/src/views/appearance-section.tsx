import { useId, useMemo, useState } from 'react'
import { SettingsSection } from '../components/layout/settings-section'
import { Button } from '../components/ui/button'
import { ErrorNote } from '../components/error-note'
import { toUserError } from '../lib/user-error'
import { useT } from '../lib/i18n'
import type { ThemeSetting } from '../../../shared/theme'
import { LanguagePicker } from '../components/language-picker'

const applyTheme = (theme: ThemeSetting): void => {
  document.documentElement.classList.toggle('dark', theme === 'dark')
}

const currentTheme = (): ThemeSetting =>
  document.documentElement.classList.contains('dark') ? 'dark' : 'light'

// 오류는 문장이 아니라 원인을 둔다 — 문장은 그릴 때 만든다.
// 언어를 바꾸는 클릭이 실패해도 그 오류는 바꾼 언어로 보이고, 나중에 언어를 바꾸면 떠 있는 것도 따라간다
type Failure = { cause: unknown }

const AppearanceSection = (): React.JSX.Element => {
  const t = useT()
  const themeLabel = useId()
  const languageLabel = useId()
  const [theme, setTheme] = useState<ThemeSetting>(currentTheme)
  const [failure, setFailure] = useState<Failure | null>(null)
  const error = useMemo(
    () => failure && toUserError(failure.cause, t.common.saveSettingFailed),
    [failure, t]
  )

  // 화면은 이미 바뀌었다 — 기억에 못 남겼다는 것만 알린다. 다시 눌러 저장되면 그 알림을 걷는다
  const saved = (): void => setFailure(null)
  const saveFailed = (cause: unknown): void => setFailure({ cause })

  return (
    <SettingsSection id="settings-appearance" title={t.appearance.title}>
      {/* 줄마다 보이는 라벨 — 단추 글(라이트·한국어)만으로는 무엇을 고르는 줄인지 안 보였다(2026-12-07) */}
      <div className="flex items-center gap-3">
        <span id={themeLabel} className="text-callout w-16 shrink-0">
          {t.appearance.theme}
        </span>
        <div role="group" aria-labelledby={themeLabel} className="flex flex-wrap gap-2">
          {(['light', 'dark'] as const).map((value) => (
            <Button
              key={value}
              size="sm"
              variant={theme === value ? 'default' : 'outline'}
              aria-pressed={theme === value}
              data-testid={`theme-${value}`}
              onClick={() => {
                setTheme(value)
                applyTheme(value)
                window.api.setTheme(value).then(saved, saveFailed)
              }}
            >
              {value === 'light' ? t.appearance.light : t.appearance.dark}
            </Button>
          ))}
        </div>
      </div>
      <div className="mt-3 flex items-center gap-3">
        <span id={languageLabel} className="text-callout w-16 shrink-0">
          {t.appearance.language}
        </span>
        <LanguagePicker onSaved={saved} onSaveFailed={saveFailed} labelledBy={languageLabel} />
      </div>
      {error && <ErrorNote error={error} testId="appearance-error" className="mt-2" />}
    </SettingsSection>
  )
}

export default AppearanceSection
