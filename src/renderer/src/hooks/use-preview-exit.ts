// 미리보기(문서만 보기)를 끝내는 길 — 문서 화면의 읽기/문서만 전환(components/doc-mode-toggle.tsx)이 한 번 건다.
// - 문서 화면을 벗어났거나(다른 화면·홈·웹 탭), 미리보기 중에 채팅 칸이 열렸다(토글·⌘J·기록 등 어느 길이든): lib/preview-mode.ts 의 previewExit
// - Esc: 이미 처리된 Esc 와 편집기·입력칸·대화상자·메뉴 안의 Esc 는 가로채지 않는다
// - 이 전환이 사라질 때(보관함이 없어져 SetupGate 가 문서 화면 대신 안내를 보인다): 나가는 길이 없는 채 갇히지 않게 끝낸다
// 첫 화면 묶음 밖이다 — 문서 화면과 같이 받는다.
import { useEffect } from 'react'
import { chatFloats } from '../components/layout/shell-fit'
import { holdsEscape, previewExit, restoredChat } from '../lib/preview-mode'
import { useWorkbench } from '../store/workbench'

/** 기본으로 돌아간다 — 들어가기 전 값으로 나온다(채팅 칸이 문서 위에 뜨는 좁은 창이면 접힌 채) */
export const leaveToDefault = (): void => {
  const now = useWorkbench.getState()
  if (now.preview !== null)
    now.leavePreview(restoredChat(now.preview, chatFloats(window.innerWidth)))
}

export const usePreviewExit = (): void => {
  const preview = useWorkbench((s) => s.preview)
  const view = useWorkbench((s) => s.view)
  const chatOpen = useWorkbench((s) => s.chatOpen)
  const leavePreview = useWorkbench((s) => s.leavePreview)
  const previewing = preview !== null
  useEffect(() => {
    if (preview === null) return
    const exit = previewExit(preview, { view, chatOpen }, chatFloats(window.innerWidth))
    if (exit !== null) leavePreview(exit.chat)
  }, [preview, view, chatOpen, leavePreview])
  useEffect(() => {
    if (!previewing) return
    const onKey = (e: KeyboardEvent): void => {
      if (e.key !== 'Escape' || e.defaultPrevented || e.isComposing) return
      const now = useWorkbench.getState()
      if (now.preview === null || now.paletteOpen || holdsEscape(e.target)) return
      leaveToDefault()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [previewing])
  useEffect(() => () => useWorkbench.getState().leavePreview(), [])
}
