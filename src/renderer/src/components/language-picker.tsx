import { Button } from './ui/button'
import { getLanguage, showLanguage, useLanguage, useT } from '../lib/i18n'
import { cn } from '../lib/utils'
import { LANGUAGE_NAMES, LANGUAGES } from '../../../shared/language'

// 화면 언어 단추 한 줄 — 설정 > 화면과 첫 실행 시작하기가 같이 쓴다.
// 화면은 누르는 즉시 바꾸고, 기억(settings.json)에 남긴 결과만 부른 쪽에 알린다
export const LanguagePicker = ({
  testIdPrefix = 'language',
  onSaved,
  onSaveFailed,
  className,
  labelledBy
}: {
  testIdPrefix?: string
  onSaved: () => void
  onSaveFailed: (cause: unknown) => void
  className?: string
  /** 보이는 라벨의 id — 있으면 그 라벨로 묶음을 부른다(설정). 없으면 숨은 이름(시작하기) */
  labelledBy?: string
}): React.JSX.Element => {
  const t = useT()
  const language = useLanguage()
  return (
    <div
      role="group"
      aria-labelledby={labelledBy}
      aria-label={labelledBy ? undefined : t.appearance.language}
      className={cn('flex flex-wrap gap-2', className)}
    >
      {LANGUAGES.map((value) => (
        <Button
          key={value}
          size="sm"
          variant={language === value ? 'default' : 'outline'}
          aria-pressed={language === value}
          lang={value}
          data-testid={`${testIdPrefix}-${value}`}
          onClick={() => {
            // main 이 먼저 — 바뀐 직후 다시 읽는 목록이 새 언어로 답을 받는다(요청은 보낸 순서대로 처리된다)
            const saved = window.api.setLanguage(value)
            const shown = showLanguage(value).catch((cause: unknown) => {
              // 사전을 못 받아 화면은 그대로다 — 기억도 보이는 언어로 되돌린다
              void window.api.setLanguage(getLanguage()).catch(() => undefined)
              throw cause
            })
            Promise.all([saved, shown]).then(onSaved, onSaveFailed)
          }}
        >
          {LANGUAGE_NAMES[value]}
        </Button>
      ))}
    </div>
  )
}
