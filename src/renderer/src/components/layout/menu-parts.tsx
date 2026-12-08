// 레일 로고·도움말 메뉴가 같이 쓰는 몸통 조각 — 메뉴 몸통 묶음 안에서만 쓴다(첫 화면 묶음 밖).
// 명령 항목은 lib/commands.ts 의 명령을 그대로 부른다 — 이름·단축키 글자도 거기서 읽는다(새 동작 없음).
import { DropdownMenu } from 'radix-ui'
import { COMMANDS } from '../../lib/commands'
import { useWorkbench } from '../../store/workbench'

// 어두운 테마에서 떠 있는 면이 바탕과 섞이지 않게 테두리를 칸 구분선(hairline)이 아니라 border 로 둔다
export const MENU = 'z-50 min-w-60 rounded-md border border-border bg-elevated p-1 shadow-overlay'
/** 화면 가장자리에 붙지 않게 — 메뉴 몸 Content 가 같이 받는다 */
export const COLLISION_PADDING = 8
export const ITEM =
  'flex h-8 cursor-default items-center gap-2 rounded-sm px-2 text-callout text-foreground outline-none select-none data-[disabled]:opacity-40 data-[highlighted]:bg-accent'
export const LABEL = 'px-2 py-1 text-micro text-muted-foreground'
export const SEPARATOR = 'my-1 h-px bg-hairline'

/** 단축키 글자 — 흐린 글자로 오른쪽 끝에 */
export const Keys = ({ keys }: { keys: string | undefined }): React.JSX.Element | null =>
  keys === undefined ? null : (
    <span aria-hidden className="ml-auto pl-4 text-caption text-muted-foreground tabular-nums">
      {keys}
    </span>
  )

/**
 * 명령 표의 한 줄 — 눌러도 단축키와 같은 조건을 지킨다(글 고치는 중이면 못 쓰는 명령은 흐리게).
 * 편집 중인지는 초점이 아니라 store 의 편집 상태로 잰다(팔레트 목록과 같은 자)
 */
export const CommandItem = ({
  id,
  testId
}: {
  id: string
  testId?: string
}): React.JSX.Element | null => {
  const command = COMMANDS.find((c) => c.id === id)
  const editing = useWorkbench((s) => s.editing !== null)
  // 뒤로·앞으로는 갈 기록이 없으면 흐리게 — 웹 탭은 그 페이지의 기록이라 여기서 알 수 없어 열어 둔다
  const hasTarget = useWorkbench((s) =>
    s.view === 'web' || (id !== 'back' && id !== 'forward')
      ? true
      : id === 'back'
        ? s.history.cursor > 0
        : s.history.cursor >= 0 && s.history.cursor < s.history.entries.length - 1
  )
  if (command === undefined) return null
  const usable =
    hasTarget && (command.when?.(useWorkbench.getState(), { editing, textarea: false }) ?? true)
  return (
    <DropdownMenu.Item
      data-testid={testId}
      disabled={!usable}
      className={ITEM}
      onSelect={() => command.run(useWorkbench.getState())}
    >
      <span className="min-w-0 flex-1 truncate">{command.label}</span>
      <Keys keys={command.keys} />
    </DropdownMenu.Item>
  )
}
