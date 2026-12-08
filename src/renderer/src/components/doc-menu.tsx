// 문서 머리의 "…" 단추 — 누르면 메뉴(이름 바꾸기 · 오른쪽에 열기 · 새 노트 · 이 문서의 기록 · 파일 탐색기에서 보기 · 휴지통, 몸통은 doc-menu-body.tsx).
// 단추만 첫 화면 몫이고 메뉴 몸통은 처음 쓸 때 받는다(레일 로고·도움말 메뉴와 같은 길).
import { useState } from 'react'
import { MoreHorizontal } from 'lucide-react'
import { lazyPart, type PartFailure } from './lazy-part'
import { RetryPartButton } from './retry-part-button'
import { Button } from './ui/button'
import { useT } from '../lib/i18n'

type BodyProps = { children: React.ReactElement; wantOpen: boolean; rel: string }

const DocMenuBody = lazyPart<BodyProps>(
  () => import('./doc-menu-body').then((m) => m.DocMenuBody),
  // 받는 동안은 같은 단추를 그대로 — 누르면 받자마자 열리게 알려 둔다
  ({ children }: BodyProps) => children,
  // 못 받으면 말없이 죽은 단추로 두지 않는다 — 다시 불러오기
  ({ onRetry }: PartFailure) => <RetryPartButton onRetry={onRetry} className="size-8" />
)

export const DocMenu = ({ rel }: { rel: string }): React.JSX.Element => {
  const t = useT()
  const [wantOpen, setWantOpen] = useState(false)
  return (
    <DocMenuBody wantOpen={wantOpen} rel={rel}>
      <Button
        variant="outline"
        size="icon"
        className="size-8"
        data-testid="doc-menu"
        aria-label={t.wikiDoc.more}
        title={t.wikiDoc.moreHint}
        // 받는 동안 눌렀으면 받자마자 연다 — 받은 뒤에는 메뉴 자신의 누름이 연다
        onClick={() => setWantOpen(true)}
      >
        <MoreHorizontal aria-hidden />
      </Button>
    </DocMenuBody>
  )
}
