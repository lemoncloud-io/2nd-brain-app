// 창 머리줄 왼쪽의 홈 단추 — 홈 화면(views/home-view.tsx)을 탭으로 연다. 이미 열려 있으면 그 탭으로 간다.
// 단추만 첫 화면 몫이고 홈 화면은 처음 볼 때 받는다
import { House } from 'lucide-react'
import { useWorkbench } from '../../store/workbench'
import { useT } from '../../lib/i18n'
import { Button } from '../ui/button'

export const HomeButton = (): React.JSX.Element => {
  const t = useT()
  const openHome = useWorkbench((s) => s.openHome)
  const onHome = useWorkbench((s) => s.view === 'home')
  return (
    <Button
      variant="ghost"
      size="icon"
      data-testid="home-open"
      aria-label={t.views.home}
      title={t.views.home}
      aria-pressed={onHome}
      onClick={openHome}
      // 35 줄 안에 초점 링까지 들어가게 32
      className="size-8"
    >
      <House aria-hidden />
    </Button>
  )
}
