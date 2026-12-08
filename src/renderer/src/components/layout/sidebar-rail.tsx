// 사이드바 맨 왼쪽 레일(Onlook 레퍼런스) — 로고 아래로 아이콘 칸이 서고, 칸마다 아래에 글자가 붙는다.
// 아이콘만 있는 레일은 처음 여는 사람이 뜻을 배워야 해서 글자를 늘 보인다(2026-12-08 — 그 전 "글자 메뉴" 결정을 레일+글자로 바꿨다).
import { cn } from '../../lib/utils'
import { RAIL_WIDTH } from './shell-fit'

type RailButtonProps = {
  id: string
  label: string
  icon: React.ComponentType<{ className?: string; 'aria-hidden'?: boolean }>
  active: boolean
  badge?: number
  /** 배지 수의 풀이처럼 늘 들려야 하는 말 — 레일이 좁아 화면에는 안 쓰고 이름 뒤에 읽힌다 */
  detail?: string
  /** 마우스를 올리면 보이는 설명 */
  title?: string
  onClick: () => void
}

/**
 * 레일 칸 겉모양 — 메뉴를 여는 칸(도움말)도 같은 모양을 쓴다.
 * 초점 링은 칸 안쪽에 그린다 — 레일은 세로 스크롤 상자라 가로도 잘려, 바깥 링(`focus-ring`)은 양옆이 사라졌다.
 * 안쪽 여백을 늘려 바깥 링을 살리면 60 폭에서 "Knowledge" 가 잘린다(탭 띠 `doc-tabs` 와 같은 처리)
 */
export const RAIL_ITEM =
  'group flex w-full flex-col items-center gap-1 rounded-md py-1 outline-none focus-visible:ring-2 focus-visible:ring-primary-ink focus-visible:ring-inset'

/** 레일 칸 속 — 아이콘 면(배지)과 아래 글자 */
export const RailItemInner = ({
  id,
  label,
  icon: Icon,
  active,
  badge
}: Pick<RailButtonProps, 'id' | 'label' | 'icon' | 'active' | 'badge'>): React.JSX.Element => (
  <>
    <span
      className={cn(
        'relative flex size-8 items-center justify-center rounded-md',
        active
          ? 'bg-accent text-foreground'
          : 'text-muted-foreground group-hover:bg-accent/60 group-hover:text-foreground'
      )}
    >
      <Icon aria-hidden className="size-4" />
      {badge !== undefined && badge > 0 && (
        <span
          data-testid={`nav-badge-${id}`}
          aria-hidden
          className="absolute -top-1 -right-1.5 min-w-4 rounded-full bg-primary px-1 text-center text-micro text-primary-foreground tabular-nums"
        >
          {badge}
        </span>
      )}
    </span>
    <span
      className={cn(
        // 자르지 않고 두 줄까지 — "지식 관리"·"Knowledge" 가 60 폭에서 말줄임이 되면 뜻이 사라진다
        'line-clamp-2 w-full text-center text-micro leading-tight break-keep',
        active ? 'text-foreground' : 'text-muted-foreground group-hover:text-foreground'
      )}
    >
      {label}
    </span>
  </>
)

export const RailButton = ({
  id,
  label,
  icon,
  active,
  badge,
  detail,
  title,
  onClick
}: RailButtonProps): React.JSX.Element => (
  <button
    type="button"
    data-testid={`nav-${id}`}
    aria-current={active ? 'page' : undefined}
    title={title && detail ? `${title} — ${detail}` : (title ?? detail)}
    onClick={onClick}
    className={RAIL_ITEM}
  >
    <RailItemInner id={id} label={label} icon={icon} active={active} badge={badge} />
    {detail && (
      <span data-testid={`nav-detail-${id}`} className="sr-only">
        {detail}
      </span>
    )}
  </button>
)

export const SidebarRail = ({
  label,
  top,
  children,
  bottom
}: {
  label: string
  /** 맨 위 로고 자리 */
  top: React.ReactNode
  children: React.ReactNode
  /** 맨 아래 자리 */
  bottom?: React.ReactNode
}): React.JSX.Element => (
  <nav
    data-testid="sidebar-rail"
    aria-label={label}
    style={{ width: RAIL_WIDTH }}
    // 낮은 창·200% 확대에서 칸이 창 밖으로 잘리지 않게 세로로 민다(WCAG 1.4.10)
    className="scrollbar-none flex shrink-0 flex-col items-center gap-1 overflow-y-auto border-r border-hairline px-0.5 py-2"
  >
    <div className="flex size-8 shrink-0 items-center justify-center">{top}</div>
    <div aria-hidden className="my-1 h-px w-6 shrink-0 bg-hairline" />
    {children}
    <div className="min-h-2 flex-1" />
    {bottom}
  </nav>
)
