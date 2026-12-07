// 사용 안내를 한 번 봤는지 — 시작하기를 끝낸 적 없는 사람이 앱을 처음 열 때 사용 안내로 한 번만 열기 위한 기록.
// start-done.ts 와 같은 이유로 webview localStorage 에 둔다(첫 화면은 엔진 확인을 기다리지 않고 정해야 한다).
// 어느 뷰로 여는지는 store/document.ts firstPlace 가 정하고, 기록은 사용 안내가 처음 그려질 때 한다(views/guide-view.tsx)
const KEY = 'second-brain.guide.seen'

/** localStorage 를 못 쓰는 환경(시크릿 창·정책)에서는 봤다고 친다 — 매번 사용 안내로 열면 시작하기가 가려진다 */
export const guideSeen = (): boolean => {
  try {
    return localStorage.getItem(KEY) === '1'
  } catch {
    return true
  }
}

export const markGuideSeen = (): void => {
  try {
    localStorage.setItem(KEY, '1')
  } catch {
    // 못 적어도 guideSeen 이 봤다고 친다 — 막을 일은 아니다
  }
}
