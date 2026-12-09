// 명령 표 이름(renderer lib/commands.ts)과 채팅 `/` 명령(lib/chat-commands.ts)
export const commands = {
  palette: '문서 찾아 열기',
  paletteCommands: '명령 팔레트',
  randomPage: '아무 위키 페이지나 열기',
  ask: '채팅 입력칸으로 가기',
  chatToggle: '채팅 칸 여닫기',
  find: '본문에서 찾기',
  back: '뒤로',
  forward: '앞으로',
  tabNew: '새 탭',
  // ⌘N 도 새 탭을 연다(빈 탭의 "새 노트 만들기" 로 이어진다) — 이름이 tabNew 와 같아야 단축키 목록에서 한 줄로 묶인다(shortcut-rows.ts)
  noteNew: '새 탭',
  tabClose: '이 탭 닫기',
  tabPrev: '왼쪽 탭으로',
  tabNext: '오른쪽 탭으로',
  tabN: (n: number): string => `${n}번째 탭으로`,
  tabLast: '마지막 탭으로',
  settings: '설정 열기'
}
