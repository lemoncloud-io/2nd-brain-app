// 문서 머리 메뉴 몸통 — 이름 바꾸기 · 오른쪽에 열기 · 새 노트 · 이 문서의 기록 · 파일 탐색기에서 보기 · 휴지통.
// 눌러야 뜨는 것이라 lazyPart 로 받는다(doc-menu.tsx). 새 동작은 없다 — 트리 오른쪽 클릭 메뉴가 하던 일을 같은 길로 부른다:
// 이름 바꾸기·새 노트·휴지통은 store 의 `requestTree` 로 파일 트리에 시킨다(이름 칸·휴지통 확인 창은 트리가 한 벌만 든다).
import { useRef } from 'react'
import { DropdownMenu } from 'radix-ui'
import { Columns2, FilePlus, FolderSearch, History, Pencil, Trash2 } from 'lucide-react'
import { fileManagerName, usePlatform } from '../hooks/use-platform'
import { useT } from '../lib/i18n'
import { useWorkbench } from '../store/workbench'
import { chatFloats, fitsSidebar } from './layout/shell-fit'
import { COLLISION_PADDING, DANGER, ICON, ITEM, MENU, SEPARATOR } from './layout/menu-style'

const ROW = `${ITEM} ${ICON}`

export const DocMenuBody = ({
  children,
  wantOpen,
  rel
}: {
  /** 눌리는 "…" 단추 — 메뉴가 이 단추에 붙는다 */
  children: React.ReactElement
  /** 받는 동안 눌렀다 — 받자마자 연다 */
  wantOpen: boolean
  /** 메뉴가 다루는 문서 */
  rel: string
}): React.JSX.Element => {
  const text = useT()
  const t = text.wikiDoc
  const platform = usePlatform()
  const openSplit = useWorkbench((s) => s.openSplit)
  const toggleHistory = useWorkbench((s) => s.toggleHistory)
  const send = useWorkbench((s) => s.requestTree)
  // 이름 칸을 시킨 뒤 채팅 칸이 도킹돼 사이드바 자리가 모자라면 채팅 칸을 접는다(문서 + 사이드바 우선) —
  // 미리보기 중이면 요청이 먼저 나오며 채팅 칸이 돌아오므로 요청 뒤에 잰다
  const requestTree = (kind: 'rename' | 'newNote' | 'trash', target: string): void => {
    send(kind, target)
    const width = window.innerWidth
    if (
      kind !== 'trash' &&
      !fitsSidebar(width, useWorkbench.getState().chatOpen && !chatFloats(width))
    )
      useWorkbench.setState({ chatOpen: false })
  }
  const historyShown = useWorkbench((s) => s.chatOpen && s.chatTab === 'history')
  // 이름 칸을 여는 항목(바꾸기·새 노트)은 닫힐 때 초점을 단추로 돌리지 않는다 — Radix 의 초점 복귀가
  // 이름 칸의 다음-프레임 잡기보다 늦게 와서 막 열린 칸을 낚아챈다(트리 메뉴와 같은 이유, tree-entry-menu.tsx)
  const willEdit = useRef(false)
  // 이름 칸·새 노트 칸은 사이드바에 선다 — 채팅 칸을 접어도 사이드바가 못 들어가는 창이면 막는다(펴 봐야 안 보인다)
  const room = fitsSidebar(window.innerWidth, false)
  return (
    <DropdownMenu.Root
      defaultOpen={wantOpen}
      onOpenChange={(open) => open && (willEdit.current = false)}
    >
      <DropdownMenu.Trigger asChild>{children}</DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content
          align="end"
          collisionPadding={COLLISION_PADDING}
          data-testid="doc-menu-list"
          onCloseAutoFocus={(e) => {
            if (willEdit.current) e.preventDefault()
          }}
          className={MENU}
        >
          <DropdownMenu.Item
            data-testid="doc-menu-rename"
            className={ROW}
            disabled={!room}
            title={room ? undefined : t.needsRoom}
            onSelect={() => {
              willEdit.current = true
              requestTree('rename', rel)
            }}
          >
            <Pencil aria-hidden /> {text.files.rename}
          </DropdownMenu.Item>
          <DropdownMenu.Item
            data-testid="doc-menu-split"
            className={ROW}
            onSelect={() => openSplit(rel)}
          >
            <Columns2 aria-hidden /> {t.openSplit}
          </DropdownMenu.Item>
          <DropdownMenu.Item
            data-testid="doc-menu-new-note"
            className={ROW}
            disabled={!room}
            title={room ? undefined : t.needsRoom}
            onSelect={() => {
              willEdit.current = true
              requestTree('newNote', rel)
            }}
          >
            <FilePlus aria-hidden /> {text.files.newNoteHere}
          </DropdownMenu.Item>
          <DropdownMenu.CheckboxItem
            data-testid="doc-menu-history"
            className={ROW}
            checked={historyShown}
            onCheckedChange={toggleHistory}
          >
            <History aria-hidden /> {t.history}
          </DropdownMenu.CheckboxItem>
          <DropdownMenu.Item
            data-testid="doc-menu-reveal"
            className={ROW}
            onSelect={() => void window.api.revealInFinder(rel)}
          >
            <FolderSearch aria-hidden /> {text.shell.revealIn(fileManagerName(platform))}
          </DropdownMenu.Item>
          <DropdownMenu.Separator className={SEPARATOR} />
          <DropdownMenu.Item
            data-testid="doc-menu-trash"
            className={`${ROW} ${DANGER}`}
            onSelect={() => requestTree('trash', rel)}
          >
            <Trash2 aria-hidden /> {text.files.trash}
          </DropdownMenu.Item>
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  )
}
