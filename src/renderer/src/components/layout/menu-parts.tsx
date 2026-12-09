// 레일 로고·도움말 메뉴 몸통 조각 — 메뉴 몸통 묶음 안에서만 쓴다(첫 화면 묶음 밖). 모양 상수·단축키 글자는 menu-style.tsx 에 있고 여기서 다시 내보낸다.
// 첫 화면 묶음인 트리 메뉴는 menu-style 만 가져온다 — 이 파일의 DropdownMenu·명령 표가 첫 묶음에 딸려 오지 않게.
// 명령 항목은 lib/commands.ts 의 명령을 그대로 부른다 — 이름·단축키 글자도 거기서 읽는다(새 동작 없음).
import { DropdownMenu } from 'radix-ui'
import { COMMANDS } from '../../lib/commands'
import { useWorkbench } from '../../store/workbench'
import { ITEM, Keys } from './menu-style'

export { COLLISION_PADDING, DANGER, ICON, ITEM, Keys, LABEL, MENU, SEPARATOR } from './menu-style'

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
