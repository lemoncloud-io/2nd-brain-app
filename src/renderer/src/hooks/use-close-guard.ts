// 저장 안 한 편집이 있으면 창 닫기·종료를 main 이 막는다(Tauri 에는 beforeunload 로 막을 길이 없다).
// 편집 표시를 main 에 밀고, 막혔다는 푸시가 오면 앱이 쓰는 같은 확인("계속 편집 / 버리기")을 세운다.
// 버리기를 고르면 closeWindow 가 창을 닫거나, ⌘Q 가 막혔던 거면 종료를 잇는다.
import { useEffect } from 'react'
import { useWorkbench } from '../store/workbench'

export const useCloseGuard = (): void => {
  const editorDirty = useWorkbench((s) => s.editorDirty)

  useEffect(() => {
    window.api.setEditorDirty(editorDirty).catch((error: unknown) => console.error(error))
  }, [editorDirty])

  useEffect(
    () =>
      window.api.onCloseBlocked(() => {
        useWorkbench.getState().leaveEditor(() => {
          window.api.closeWindow().catch((error: unknown) => console.error(error))
        })
      }),
    []
  )
}
