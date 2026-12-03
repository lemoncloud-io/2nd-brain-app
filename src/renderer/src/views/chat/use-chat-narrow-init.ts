// 좁은 창에서 채팅 칸은 접힌 채로 — 떠 있는 채팅이 문서를 덮는다.
// 처음 열 때와, 창이 문서+채팅 최소보다 좁아지는 순간(창 줄이기·화면 확대)에 닫는다.
// 좁은 채로 사용자가 다시 열면 존중한다 — 다음에 닫는 것은 넓어졌다가 다시 좁아질 때다(리사이즈마다가 아니다).
// 넓어지면 이 훅이 닫은 칸만 다시 연다 — 사람이 열고 닫은 칸(그 사이 chatOpen 이 바뀐 것)은 그대로 둔다.
// 멱등한 set이라 StrictMode 이중 마운트에도 안전하다(toggle이 아니다).
import { useEffect, useRef } from 'react'
import { useWorkbench } from '../../store/workbench'

export const useChatNarrowInit = (floating: boolean): void => {
  const autoClosed = useRef(false)
  useEffect(
    () =>
      useWorkbench.subscribe((state, prev) => {
        if (state.chatOpen !== prev.chatOpen) autoClosed.current = false
      }),
    []
  )
  useEffect(() => {
    const { chatOpen } = useWorkbench.getState()
    if (floating) {
      if (!chatOpen) return
      useWorkbench.setState({ chatOpen: false })
      autoClosed.current = true
    } else if (autoClosed.current) {
      autoClosed.current = false
      if (!chatOpen) useWorkbench.setState({ chatOpen: true })
    }
  }, [floating])
}
