// 쓸 때 받는 조각을 못 받았을 때(업데이트로 파일이 바뀐 직후·디스크 오류) 그 조각의 "열림" 표시를 내려 두는 자리.
// 그대로 두면 열림이 true 로 남아 단추를 다시 눌러도 열려 있는 줄 알고 아무 일이 없다. 내려 두면 다음 누름이 다시 받는다.
// 못 받은 일은 lazyPart 경계가 기록한다(lazy-part.tsx reportRenderError). lazyPart 의 `Failed` 자리에 쓴다.
import { useEffect } from 'react'

export const ResetOnFail = ({ reset }: { reset: () => void }): null => {
  useEffect(() => reset(), [reset])
  return null
}
