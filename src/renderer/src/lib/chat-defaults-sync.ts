// 채팅 기본값(묻는 방식)을 설정 화면이 저장하면 채팅 칸이 다시 읽도록 창에 한 번 알린다 —
// 엔진 설정의 engine-settings-sync 와 같은 꼴. 저장된 값의 정본은 settings.json 이다.
const EVENT = 'doki:chat-defaults-changed'

export const announceChatDefaults = (): void => {
  window.dispatchEvent(new Event(EVENT))
}

/** 설정이 채팅 기본값을 저장하면 부른다 — 되돌린 함수로 구독을 끊는다 */
export const onChatDefaultsChanged = (listener: () => void): (() => void) => {
  window.addEventListener(EVENT, listener)
  return () => window.removeEventListener(EVENT, listener)
}
