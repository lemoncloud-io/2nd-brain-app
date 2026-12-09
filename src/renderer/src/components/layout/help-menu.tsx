// 레일 맨 아래 "도움말" 칸 — 누르면 도움말 메뉴(사용 안내 · 둘러보기 · 단축키 · 시작하기 · 문제 알리기, 몸통은 help-menu-body.tsx).
// 도움을 받는 입구는 이 칸 하나다 — 레일에 따로 있던 사용 안내 칸과 글자 없는 "?" 단추를 합쳤다(2026-12-09). 사용 안내를 보는 중이면 이 칸이 켜진다.
// 단추만 첫 화면 몫이고 메뉴 몸통은 처음 쓸 때 받는다.
import { useState } from 'react'
import { CircleHelp } from 'lucide-react'
import { lazyMenuBody, showChildren } from '../lazy-menu-body'
import { useWorkbench } from '../../store/workbench'
import { useT } from '../../lib/i18n'
import { RAIL_ITEM, RailItemInner } from './sidebar-rail'

type BodyProps = { children: React.ReactElement; wantOpen: boolean }

const HelpMenuBody = lazyMenuBody<BodyProps>(
  () => import('./help-menu-body').then((m) => m.HelpMenuBody),
  'size-8',
  showChildren
)

export const HelpMenu = (): React.JSX.Element => {
  const t = useT()
  const onGuide = useWorkbench((s) => s.view === 'guide')
  const [wantOpen, setWantOpen] = useState(false)
  return (
    <HelpMenuBody wantOpen={wantOpen}>
      {/* 이름은 보이는 글("도움말") 그대로 — 메뉴를 여는 단추라 지금 자리(aria-current)는 달지 않는다 */}
      <button
        type="button"
        data-testid="help-menu"
        onClick={() => setWantOpen(true)}
        className={RAIL_ITEM}
      >
        <RailItemInner id="help" label={t.shell.helpMenu.open} icon={CircleHelp} active={onGuide} />
      </button>
    </HelpMenuBody>
  )
}
