// 승인 화면 문구 — 확인 바·목록 위 줄·결과 카드가 같은 문장을 쓴다. 고정 문장은 사전(`t.review`), 여기는 인자로 짓는 것만.
// 되돌릴 수 있는 기한(`t.review.undoWindow`)은 `main/review/review-service.ts` `undoMerge` 가 정한다 — 기본 줄기의 마지막 기록이
// 이 넣기여야 되돌린다. 날짜 기한은 없다. 올리기(`approveUpload`·`teamReview`)는 `review/team-share.ts` `publishApproved`
import { getT } from './i18n'

/** 사유가 이미 "GitHub에 올리지 못했어요 — …" 로 시작하면 그 머리는 한 번만 말한다 */
export const publishFailedText = (reason: string): string => {
  const t = getT().review
  const rest = reason.startsWith(t.publishFailedHead)
    ? reason.slice(t.publishFailedHead.length).replace(/^ — /, '')
    : reason
  return t.publishFailed(rest)
}

/** 이번 승인에서 `읽기` 로 열어 본 페이지 수 — 읽지 않고 한 번에 넣는 것을 눈에 보이게 한다 */
export const readCountText = (read: number, total: number): string =>
  getT().review.readCount(read, total)

/**
 * 넣기 확인창의 GitHub 한 줄 — 저장소 주인이 나면 바로 올라가 되돌릴 수 없고, 아니면 팀 확인 요청이다.
 * 주인이 나여도 협업자가 있으면 실제로는 확인 요청으로 간다(doki-github `is_personal_repo`) — 그때는 더 조심스러운 쪽으로 틀린다.
 * 로그인·주인을 모르면 두 경우를 다 말하는 옛 문장.
 */
export const publishText = (webUrl: string, login: string | null | undefined): string => {
  const t = getT().review
  const owner = /github\.com[/:]([^/]+)\//i.exec(webUrl)?.[1]
  if (!owner || !login) return t.teamReview
  return owner.toLowerCase() === login.toLowerCase() ? t.publishSolo : t.publishTeam
}
