// 소개 투어를 한 번 봤는지 — 첫 준비를 마친 순간 투어를 한 번만 저절로 열기 위한 기록(components/start-landing.tsx).
// start-done.ts 와 같은 이유로 webview localStorage 에 둔다. 보관함을 지워 준비를 다시 해도 이 기록은 남아 또 열지 않는다
const KEY = 'second-brain.tour.seen'

/** localStorage 를 못 쓰는 환경(시크릿 창·정책)에서는 봤다고 친다 — 기록을 못 남기면 매번 열린다 */
export const tourSeen = (): boolean => {
  try {
    return localStorage.getItem(KEY) === '1'
  } catch {
    return true
  }
}

export const markTourSeen = (): void => {
  try {
    localStorage.setItem(KEY, '1')
  } catch {
    // 못 적어도 tourSeen 이 봤다고 친다 — 막을 일은 아니다
  }
}
