// 메뉴들이 같이 쓰는 모양 — 레일 로고·도움말·계정 메뉴, 문서 머리 메뉴, 트리 오른쪽 클릭 메뉴.
// 모양 상수와 단축키 글자만 둔다: 트리 메뉴는 첫 화면 묶음이라, 명령 항목(menu-parts.tsx)처럼 DropdownMenu·명령 표를 끌고 오는 것은 여기 두지 않는다.

// 어두운 테마에서 떠 있는 면이 바탕과 섞이지 않게 테두리를 칸 구분선(hairline)이 아니라 border 로 둔다
export const MENU = 'z-50 min-w-60 rounded-md border border-border bg-elevated p-1 shadow-overlay'
/** 화면 가장자리에 붙지 않게 — 메뉴 몸 Content 가 같이 받는다 */
export const COLLISION_PADDING = 8
export const ITEM =
  'flex h-8 cursor-default items-center gap-2 rounded-sm px-2 text-callout text-foreground outline-none select-none data-[disabled]:opacity-40 data-[highlighted]:bg-accent'
/** 항목 앞 아이콘 — 문서 머리 메뉴와 트리 오른쪽 클릭 메뉴가 쓴다(글자만 있는 레일 메뉴는 붙이지 않는다) */
export const ICON = '[&_svg]:size-4 [&_svg]:shrink-0 [&_svg]:text-muted-foreground'
/** 지우기 같은 되돌리기 어려운 항목 — 글자와 아이콘이 붉다 */
export const DANGER = 'text-destructive [&_svg]:text-destructive'
export const LABEL = 'px-2 py-1 text-micro text-muted-foreground'
export const SEPARATOR = 'my-1 h-px bg-hairline'

/** 단축키 글자 — 흐린 글자로 오른쪽 끝에 */
export const Keys = ({ keys }: { keys: string | undefined }): React.JSX.Element | null =>
  keys === undefined ? null : (
    <span aria-hidden className="ml-auto pl-4 text-caption text-muted-foreground tabular-nums">
      {keys}
    </span>
  )
