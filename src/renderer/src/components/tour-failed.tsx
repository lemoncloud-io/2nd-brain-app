// 소개 투어 조각을 못 받았을 때(업데이트로 파일이 바뀐 직후·디스크 오류) — 열림 표시를 내려 둔다.
// 그대로 두면 tourOpen 이 true 로 남아 알약·사용 안내 단추를 다시 눌러도 아무 일이 없다. 내려 두면 다음 누름이 다시 받는다.
// 못 받은 일은 lazyPart 경계가 기록한다(lazy-part.tsx reportRenderError)
import { useEffect } from 'react'
import { useWorkbench } from '../store/workbench'

export const TourFailed = (): null => {
  const setTourOpen = useWorkbench((s) => s.setTourOpen)
  useEffect(() => setTourOpen(false), [setTourOpen])
  return null
}
