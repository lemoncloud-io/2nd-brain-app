// 소개 투어(renderer components/tour.tsx) — 앱 화면 그림 + 제목 + 설명, 점 진행.
// 자료 넣기·위키 초안·승인·채팅 네 걸음은 사용 안내 흐름(guide.flow)의 제목·설명을 같이 쓴다 — 여기엔 투어에만 있는 것
export const tour = {
  label: '소개 투어',
  position: (at: number, total: number): string => `${total}단계 중 ${at}단계`,
  imageAlt: (title: string): string => `Doki 화면 — ${title}`,
  skip: '건너뛰기',
  back: '뒤로',
  next: '다음',
  done: '시작하기',
  vault: {
    title: '보관함과 문서',
    body: '왼쪽에 보관함의 파일이 있어요. 고른 문서는 가운데에서 읽고 고쳐요.'
  },
  ask: {
    title: '고른 글로 묻기',
    body: '문서에서 글을 고르고 "채팅에 묻기"를 누르면 그 글을 붙여 AI에게 물어요.'
  },
  team: {
    title: '팀과 나누기',
    body: 'GitHub에 연결하면 보관함을 백업하고, 팀원의 변경을 받고, 내 수정을 보낼 수 있어요.'
  }
}
