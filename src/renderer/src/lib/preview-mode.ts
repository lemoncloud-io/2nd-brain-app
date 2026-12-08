// 미리보기(문서만 보기) — 양옆 칸을 숨기는 일의 계산. 순수 함수만 둔다(store/doc-shell.ts·App.tsx 가 부른다).
//
// 칸을 숨기는 길이 둘이다.
// - 사이드바(레일 + 패널): 접지 않고 가리기만 한다 — `sidebarShown`(App 의 상태, 다음 실행에도 남는 값)은 건드리지 않으니
//   들어가기 전에 접혀 있던 칸이 나올 때 펴지지 않고, 미리보기 때문에 숨은 것이 저장되지도 않는다.
// - 채팅 칸: store 의 `chatOpen` 을 실제로 닫는다 — 열고 닫는 길이 많아(토글·⌘J·"채팅에 묻기"·기록) 어느 길이든 "칸이 열렸다" 로 읽혀야 해서다.
//   들어가기 전 값은 `preview.chat` 에 기억해 두었다가 나올 때 돌려놓는다.
import type { ViewId } from '../store/views'

/** 들어가기 전에 기억해 두는 값 — 사이드바는 가리기만 해서 채팅 칸만 기억한다 */
export type Preview = { chat: boolean }

/** 양옆 칸이 열려 있는가(레일을 포함한 사이드바 · 채팅 칸) */
export type Panels = { sidebar: boolean; chat: boolean }

/** 지금 화면에 보이는 칸 — 미리보기 중에는 둘 다 숨고, 아니면 칸이 든 값 그대로다 */
export const shownPanels = (preview: Preview | null, panels: Panels): Panels =>
  preview === null ? panels : { sidebar: false, chat: false }

/** 나온 뒤 채팅 칸 — 들어가기 전 값. 채팅 칸이 문서 위에 뜨는 좁은 창이면 접힌 채로 돌아온다(뜬 칸이 나오자마자 문서를 덮지 않게) */
export const restoredChat = (preview: Preview, floating: boolean): boolean =>
  preview.chat && !floating

/**
 * 미리보기를 끝내야 하는가, 끝낸다면 나온 뒤 채팅 칸은 어떤가(`null` 이면 그대로 둔다).
 * - 문서 화면이 아니게 됐다(다른 화면·홈·웹 탭): 들어가기 전 값으로 돌린다.
 * - 미리보기 중에 채팅 칸이 열렸다(토글·⌘J·채팅에 묻기·기록 등 어느 길이든): 사용자가 연 것이니 열린 채로 둔다.
 *   사이드바는 가리기만 했으니 따로 돌릴 것이 없다.
 */
export const previewExit = (
  preview: Preview,
  now: { view: ViewId; chatOpen: boolean },
  floating: boolean
): { chat: boolean } | null =>
  now.view !== 'doc' || now.chatOpen
    ? { chat: restoredChat(preview, floating) || now.chatOpen }
    : null

/**
 * Esc 를 이미 쓰고 있는 자리인가 — 편집기·입력칸·대화상자·메뉴 안이면 미리보기 나오기가 가로채지 않는다
 * (그 위젯의 Esc 는 "내 것 닫기·취소" 다). 이미 처리된 Esc(`defaultPrevented`)는 부르는 쪽이 따로 거른다
 */
export const holdsEscape = (target: EventTarget | null): boolean =>
  target instanceof Element &&
  target.closest('input,textarea,[contenteditable],[role$=dialog],[role=menu]') !== null
