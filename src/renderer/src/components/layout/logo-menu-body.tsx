// 레일 로고 메뉴 몸통 — 설정 ⌘, · 업데이트 확인/다시 시작 · 파일 · 보기. 눌러야 뜨는 것이라 lazyPart 로 받는다(logo-menu.tsx).
// 항목은 lib/commands.ts 의 명령을 그대로 부른다. Onlook 의 파일▸·보기▸ 는 접힌 하위 메뉴지만 여기서는 구역 제목 아래에 펴 둔다 —
// 항목이 열 개 안쪽이라 한 번에 다 보이고, 눌러 한 단계 더 들어가는 수고가 없다.
import { useState } from 'react'
import { DropdownMenu } from 'radix-ui'
import type { UseUpdate } from '../../hooks/use-update'
import { useT } from '../../lib/i18n'
import { COLLISION_PADDING, CommandItem, ITEM, LABEL, MENU, SEPARATOR } from './menu-parts'

type UpdateRow = { text: string; disabled: boolean; run: () => void }

/**
 * 업데이트 항목의 글·잠금·누르면 할 일. 받아 뒀으면 다시 시작, 확인·받는 중이면 그 말(잠금), 이 설치본이 업데이트를 안 받으면 잠금,
 * 확인이 끝났으면 그 결과(최신·실패)를 항목에 보이고 다시 누르면 다시 확인한다
 */
const updateRow = (
  { state, restarting, restart, check }: UseUpdate,
  t: ReturnType<typeof useT>['shell']
): UpdateRow => {
  const l = t.logoMenu
  switch (state?.kind) {
    case 'ready':
      return {
        text: restarting ? t.restarting : l.updateRestart(state.version),
        disabled: restarting,
        run: restart
      }
    case 'downloading':
      return { text: l.updateDownloading(Math.round(state.percent)), disabled: true, run: check }
    case 'checking':
      return { text: l.updateChecking, disabled: true, run: check }
    case 'off':
      return { text: l.update, disabled: true, run: check }
    case 'latest':
      return { text: l.updateLatest, disabled: false, run: check }
    case 'failed':
      return {
        text: state.during === 'install' ? l.updateInstallFailed : l.updateFailed,
        disabled: false,
        run: check
      }
    default:
      return { text: l.update, disabled: false, run: check }
  }
}

const UpdateItem = ({ update }: { update: UseUpdate }): React.JSX.Element => {
  const t = useT().shell
  const kind = update.state?.kind ?? null
  const { text, disabled, run } = updateRow(update, t)
  return (
    <DropdownMenu.Item
      data-testid="logo-menu-update"
      data-state={kind ?? 'unknown'}
      title={kind === 'off' ? t.logoMenu.updateOff : undefined}
      disabled={disabled}
      className={ITEM}
      onSelect={(e) => {
        // 확인은 메뉴를 열어 둔다 — 닫히면 "확인하는 중…" 과 결과(최신·실패)가 안 보인다. 다시 시작은 앱이 내려가니 닫는다
        if (kind !== 'ready') e.preventDefault()
        run()
      }}
    >
      <span className="min-w-0 flex-1 truncate">{text}</span>
    </DropdownMenu.Item>
  )
}

export const LogoMenuBody = ({
  children,
  wantOpen,
  update
}: {
  /** 눌리는 로고 단추 — 메뉴가 이 단추에 붙는다 */
  children: React.ReactElement
  /** 받는 동안 눌렀다 — 받자마자 연다 */
  wantOpen: boolean
  update: UseUpdate
}): React.JSX.Element => {
  const t = useT().shell.logoMenu
  const [open, setOpen] = useState(wantOpen)
  return (
    <DropdownMenu.Root open={open} onOpenChange={setOpen}>
      <DropdownMenu.Trigger asChild>{children}</DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content
          align="start"
          side="right"
          sideOffset={8}
          collisionPadding={COLLISION_PADDING}
          className={MENU}
        >
          <CommandItem id="settings" testId="logo-menu-settings" />
          <UpdateItem update={update} />
          <DropdownMenu.Separator className={SEPARATOR} />
          <DropdownMenu.Label className={LABEL}>{t.file}</DropdownMenu.Label>
          <CommandItem id="tab-new" testId="logo-menu-new-tab" />
          <CommandItem id="tab-close" testId="logo-menu-close-tab" />
          <DropdownMenu.Separator className={SEPARATOR} />
          <DropdownMenu.Label className={LABEL}>{t.view}</DropdownMenu.Label>
          <CommandItem id="chat-toggle" testId="logo-menu-chat-toggle" />
          <CommandItem id="ask" testId="logo-menu-ask" />
          <CommandItem id="back" testId="logo-menu-back" />
          <CommandItem id="forward" testId="logo-menu-forward" />
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  )
}
