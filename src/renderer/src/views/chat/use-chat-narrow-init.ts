// 좁은 창에서 채팅 칸은 접힌 채로 — 떠 있는 채팅이 문서를 덮는다.
// 처음 열 때와, 창이 문서+채팅 최소보다 좁아지는 순간(창 줄이기·화면 확대)에 닫는다.
// 좁은 채로 사용자가 다시 열면 존중한다 — 다음에 닫는 것은 넓어졌다가 다시 좁아질 때다(리사이즈마다가 아니다).
// 멱등한 set이라 StrictMode 이중 마운트에도 안전하다(toggle이 아니다).
import { useEffect } from 'react'
import { useWorkbench } from '../../store/workbench'

export const useChatNarrowInit = (floating: boolean): void => {
  useEffect(() => {
    if (floating) useWorkbench.setState({ chatOpen: false })
  }, [floating])
}
