// 창 맨 위 한 줄(Onlook 레퍼런스) — macOS 는 제목 줄을 Overlay 로 숨겨(tauri.conf.json) 이 줄이 창 머리다.
// 신호등 자리 · 사이드바 접기 · 탭 띠 · 빈 끌기 칸 · 오른쪽 단추. 끌기는 줄 자체와 빈 칸에만 단다
// (`data-tauri-drag-region` 은 그 요소에서 누를 때만 끈다 — 단추·탭은 그대로 눌린다).
import { cn } from '../../lib/utils'
import { bootState } from '../../lib/tauri-api/core'
import { TRAFFIC_LIGHT_INSET, WINDOW_BAR_HEIGHT } from './shell-fit'

/**
 * macOS Tauri 창만 제목 줄이 Overlay 다 — Windows 는 기본 제목 줄, 웹 e2e 는 브라우저라 신호등이 없다.
 * Tauri 창인지는 Rust 가 심는 부팅 값으로 본다 — 웹 e2e 의 mockIPC 도 `__TAURI_INTERNALS__` 를 깐다
 */
const trafficLights = (): boolean =>
  bootState() !== undefined && navigator.userAgent.includes('Mac')

export const WindowBar = ({
  leading,
  trailing,
  children
}: {
  leading: React.ReactNode
  trailing: React.ReactNode
  children: React.ReactNode
}): React.JSX.Element => {
  const lights = trafficLights()
  return (
    <header
      data-testid="window-bar"
      data-tauri-drag-region
      data-traffic-lights={lights ? '' : undefined}
      style={{ height: WINDOW_BAR_HEIGHT, paddingLeft: lights ? TRAFFIC_LIGHT_INSET : undefined }}
      className={cn(
        'flex shrink-0 items-center gap-1 border-b border-hairline bg-sidebar pr-1.5',
        !lights && 'pl-1.5'
      )}
    >
      {leading}
      {children}
      <div data-testid="window-bar-drag" data-tauri-drag-region className="h-full min-w-6 flex-1" />
      {trailing}
    </header>
  )
}
