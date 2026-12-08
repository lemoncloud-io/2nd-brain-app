// 설정 대화상자 조각을 못 받았을 때(업데이트로 파일이 바뀐 직후·디스크 오류) — 열림 표시를 내리고 호스트를 걷는다.
// 그대로 두면 settingsOpen 이 true 로 남아 레일·메뉴·⌘, 를 다시 눌러도 아무 일이 없다. 내려 두면 다음 누름이 다시 받는다
// (호스트를 걷어야 실패한 조각 대신 새로 받는다).
// 못 받은 일은 lazyPart 경계가 기록한다(lazy-part.tsx reportRenderError)
import { useEffect } from 'react'
import { useWorkbench } from '../store/workbench'

export const SettingsFailed = ({ onFailed }: { onFailed: () => void }): null => {
  const closeSettings = useWorkbench((s) => s.closeSettings)
  useEffect(() => {
    closeSettings()
    onFailed()
  }, [closeSettings, onFailed])
  return null
}
