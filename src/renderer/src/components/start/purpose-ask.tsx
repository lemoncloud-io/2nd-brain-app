// 첫 질문 한 칸 — 계정·설치보다 먼저 무엇을 하려는지 묻는다. 답은 보관함이 생기기 전까지 설정에 두고,
// 보관함이 열리면 main 이 방향 문서(purpose.md)에 적어 커밋한다. 답하지 않고 넘어가도 된다.
import { useId, useState } from 'react'
import { ArrowRight } from 'lucide-react'
import { Button } from '../ui/button'
import { Input } from '../ui/input'
import { ErrorNote } from '../error-note'
import { toUserError, type UserError } from '../../lib/user-error'
import { getT, useT } from '../../lib/i18n'
import { cn } from '../../lib/utils'

export const PurposeAsk = ({
  onDone,
  initial,
  hideLabel = false
}: {
  /** 답을 저장했으면 그 답, 건너뛰었으면 null */
  onDone: (answer: string | null) => void
  /** 끝난 단계를 다시 열었을 때 — 적어 둔 답에서 고친다 */
  initial?: string
  /** 첫 실행 덮개는 같은 질문을 큰 제목으로 이미 묻는다 — 칸 이름은 화면 읽기에만 */
  hideLabel?: boolean
}): React.JSX.Element => {
  const t = useT()
  const [text, setText] = useState(initial ?? '')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<UserError | null>(null)
  const id = useId()

  const save = (): void => {
    setBusy(true)
    setError(null)
    window.api
      .setOnboardingPurpose(text)
      .then(onDone)
      .catch((e: unknown) => setError(toUserError(e, getT().vaultSetup.purposeSaveFailed)))
      .finally(() => setBusy(false))
  }

  return (
    <form
      data-testid="purpose-ask"
      className="flex flex-col gap-2"
      onSubmit={(e) => {
        e.preventDefault()
        if (text.trim() !== '') save()
      }}
    >
      <label htmlFor={id} className={hideLabel ? 'sr-only' : 'text-callout text-label'}>
        {t.onboarding.purposeQuestion}
      </label>
      {/* 고르기만 해도 답이 된다(Onlook 칩) — 고른 칩은 흰 면, 답 칸에서 이어 고칠 수 있다 */}
      <div className="flex flex-wrap gap-2" role="group" aria-label={t.onboarding.purposeQuestion}>
        {t.onboarding.purposeChips.map((chip, index) => (
          <button
            key={chip}
            type="button"
            data-testid={`purpose-chip-${index}`}
            aria-pressed={text === chip}
            onClick={() => setText(chip)}
            className={cn(
              'focus-ring tactile rounded-full border px-3 py-1.5 text-callout',
              text === chip
                ? 'border-foreground bg-accent font-medium text-foreground'
                : 'border-hairline text-foreground hover:bg-accent'
            )}
          >
            {chip}
          </button>
        ))}
      </div>
      <Input
        id={id}
        data-testid="purpose-answer"
        maxLength={300}
        value={text}
        placeholder={t.onboarding.purposePlaceholder}
        onChange={(e) => setText(e.target.value)}
      />
      <p className="text-caption text-muted-foreground">{t.onboarding.purposeNote}</p>
      <div className="flex flex-wrap items-center gap-2">
        <Button
          size="sm"
          type="submit"
          // 다시 연 단계는 아래 "계속" 이 주 단추다 — 고친 답 저장은 보조로
          variant={initial === undefined ? 'default' : 'outline'}
          data-testid="purpose-save"
          disabled={busy || text.trim() === ''}
        >
          {t.vaultSetup.purposeSave} <ArrowRight aria-hidden />
        </Button>
        <Button
          size="sm"
          variant="ghost"
          type="button"
          data-testid="purpose-skip"
          disabled={busy}
          onClick={() => onDone(null)}
        >
          {t.vaultSetup.purposeLater}
        </Button>
      </div>
      {error && <ErrorNote error={error} testId="purpose-error" />}
    </form>
  )
}
