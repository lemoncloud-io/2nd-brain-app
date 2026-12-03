import { LOGO_SHEET, LOGO_SHEETS } from '../lib/logo'
import { cn } from '../lib/utils'

// Doki 로고 — 그림 정의는 lib/logo.ts(그래프 가운데 3D 로고와 같이 쓴다).
// 사이드바 맨 위·시작하기 머리·설정 → 앱 업데이트 세 곳에만 둔다(DESIGN.md § 주 색을 쓰는 곳)
export const BrandMark = ({
  size,
  className
}: {
  size: number
  className?: string
}): React.JSX.Element => (
  <svg
    aria-hidden
    width={size}
    height={size}
    viewBox={`${LOGO_SHEET.start} ${LOGO_SHEET.start} ${LOGO_SHEET.span} ${LOGO_SHEET.span}`}
    className={cn('shrink-0', className)}
  >
    {LOGO_SHEETS.map((sheet, i) => (
      <rect
        key={sheet.color}
        x={LOGO_SHEET.start + i * LOGO_SHEET.step}
        y={LOGO_SHEET.start + i * LOGO_SHEET.step}
        width={LOGO_SHEET.size}
        height={LOGO_SHEET.size}
        rx={LOGO_SHEET.corner}
        fill={sheet.color}
        fillOpacity={sheet.opacity}
      />
    ))}
  </svg>
)
