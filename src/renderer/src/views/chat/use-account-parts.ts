// 계정 사용량 칸들 — 사용량 고리 카드(chat-bottom-menus.tsx)가 읽는다. 예전 지표 줄(ChatStatusBar)의 몫을 옮겨 왔다.
import { useCallback, useEffect, useState } from 'react'
import type { AccountUsage } from '../../../../shared/account-usage'
import { usageParts, type UsagePart } from '../../lib/usage-text'

/**
 * 계정 여유는 대화와 무관하게 흐른다 — 켜져 있을 때만 묻고, 사용률이 바뀔 때(= 턴이 시작되거나
 * 끝날 때) 다시 본다.
 * `채워짐` 까지 남은 시간은 받아 온 그때를 기준으로 굳힌다: 그리는 동안 시계를 읽으면
 * 같은 값이 렌더마다 달라진다
 */
export const useAccountParts = (
  ask: boolean,
  turnKey: unknown
): { parts: UsagePart[]; reread: () => void; rereading: boolean } => {
  const [parts, setParts] = useState<UsagePart[]>([])
  const [rereading, setRereading] = useState(false)
  // 사람이 다시 보기를 누른 횟수 — 바뀌면 effect 가 다시 돈다(턴이 안 바뀌어도)
  const [asked, setAsked] = useState(0)
  useEffect(() => {
    if (!ask) return
    let alive = true
    const take = (usage: AccountUsage | null): void => {
      if (!alive) return
      setParts(usageParts(usage, Date.now()))
      setRereading(false)
    }
    // 실패는 빈 값으로 온다 — 여유 칸만 조용히 빠진다. 명령이 없는 자리(시험)에서 던져도 같다
    Promise.resolve()
      .then(() => window.api.getAccountUsage(asked > 0))
      .then(take)
      .catch(() => take(null))
    return () => {
      alive = false
    }
  }, [ask, turnKey, asked])
  const reread = useCallback((): void => {
    setRereading(true)
    setAsked((n) => n + 1)
  }, [])
  // 묻지 않는 동안에는 들고 있던 값도 쓰지 않는다 — 채팅 칸은 마운트를 유지하므로, 그러지 않으면
  // claude 대화에서 받은 여유가 codex 대화에 그대로 남는다
  return { parts: ask ? parts : [], reread, rereading }
}
