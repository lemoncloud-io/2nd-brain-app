// 설정 카드 안 한 행 — settings-section.tsx 와 따로 둔다(그 파일의 StatusDot 은 첫 화면 사이드바가 쓴다).
/**
 * 카드 안 한 행 — 왼쪽에 이름과 한 줄 설명, 오른쪽에 컨트롤(Onlook 설정 대화상자). 좁으면 컨트롤이 아래로 내려간다.
 * 긴 설명은 두 줄까지만 보이고 전체는 마우스를 올린 설명(title)에 둔다
 */
export const SettingsRow = ({
  label,
  labelId,
  htmlFor,
  description,
  descriptionTestId,
  children
}: {
  label: string
  /** 이름 글에 붙일 id — 묶음 컨트롤이 aria-labelledby 로 가리킨다 */
  labelId?: string
  /** 컨트롤이 select·input 이면 그 id — 라벨이 그 칸에 걸린다 */
  htmlFor?: string
  description?: string
  descriptionTestId?: string
  children: React.ReactNode
}): React.JSX.Element => (
  <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2 border-b border-hairline py-3 first:pt-0 last:border-b-0 last:pb-0">
    <div className="min-w-0 flex-1 basis-56">
      {htmlFor ? (
        <label htmlFor={htmlFor} className="text-callout">
          {label}
        </label>
      ) : (
        <p id={labelId} className="text-callout">
          {label}
        </p>
      )}
      {description && (
        <p
          data-testid={descriptionTestId}
          title={description}
          className="mt-0.5 line-clamp-2 text-caption text-muted-foreground"
        >
          {description}
        </p>
      )}
    </div>
    <div className="flex min-w-0 max-w-full flex-wrap items-center gap-2">{children}</div>
  </div>
)
