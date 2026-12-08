// 리더에서 글을 고르면 그 위에 뜨는 "채팅에 묻기" 단추(2026-12-08 Onlook 레퍼런스 — 고른 글 칩).
// 누르면 고른 글이 채팅 입력칸 위 칩으로 실리고(store.quoteInChat) 다음 질문 앞에 인용으로 간다.
// 리더 안에서 고른 글에만 뜬다 — 단추를 누르는 동안 고른 글이 풀리지 않게 mousedown 은 막는다.
import { useEffect, useState } from 'react'
import { MessageSquareQuote } from 'lucide-react'
import { useWorkbench } from '../../store/workbench'
import { useT } from '../../lib/i18n'

type Spot = { text: string; top: number; left: number }

export const SelectionAsk = ({
  rel,
  targetRef
}: {
  rel: string
  /** 고른 글이 이 안에 있을 때만 뜬다 */
  targetRef: React.RefObject<HTMLElement | null>
}): React.JSX.Element | null => {
  const t = useT()
  const quoteInChat = useWorkbench((s) => s.quoteInChat)
  const [spot, setSpot] = useState<Spot | null>(null)

  useEffect(() => {
    const read = (): void => {
      const selection = window.getSelection()
      const target = targetRef.current
      if (!selection || selection.isCollapsed || selection.rangeCount === 0 || !target) {
        setSpot(null)
        return
      }
      const range = selection.getRangeAt(0)
      const text = selection.toString().trim()
      if (text === '' || !target.contains(range.commonAncestorContainer)) {
        setSpot(null)
        return
      }
      const rect = range.getBoundingClientRect()
      // 창 가장자리에서 단추가 잘리지 않게 가운데 자리를 창 안으로 당긴다(단추 폭 ≈ 120)
      const left = Math.min(window.innerWidth - 64, Math.max(64, rect.left + rect.width / 2))
      setSpot({ text, top: Math.max(8, rect.top - 40), left })
    }
    document.addEventListener('selectionchange', read)
    // 스크롤하면 고른 글이 움직인다 — 단추 자리를 다시 잰다
    window.addEventListener('scroll', read, true)
    return () => {
      document.removeEventListener('selectionchange', read)
      window.removeEventListener('scroll', read, true)
    }
  }, [targetRef])

  if (spot === null) return null
  return (
    <button
      type="button"
      data-testid="ask-selection"
      title={t.chatView.chips.askSelectionHint}
      // 누르는 순간 고른 글이 풀리면 무엇을 실을지 잃는다
      onMouseDown={(e) => e.preventDefault()}
      onClick={() => {
        quoteInChat({ text: spot.text, rel })
        window.getSelection()?.removeAllRanges()
        setSpot(null)
      }}
      style={{ top: spot.top, left: spot.left }}
      className="focus-ring tactile fixed z-40 inline-flex h-8 -translate-x-1/2 items-center gap-1.5 rounded-lg border border-hairline bg-elevated px-2.5 text-callout text-foreground shadow-raised hover:bg-accent dark:border-muted-foreground/40 dark:bg-accent"
    >
      <MessageSquareQuote aria-hidden className="size-3.5" />
      {t.chatView.chips.askSelection}
    </button>
  )
}
