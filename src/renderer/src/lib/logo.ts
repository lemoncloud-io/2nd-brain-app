// Doki 로고 — 둥근 사각 세 장(Coral·Saffron·Teal)이 대각선으로 겹친다. 랜딩(doki-landing-front index.html
// #i-mark)과 같은 그림이다: 뒤 두 장은 .92 불투명이라 겹친 자리가 비쳐 보이고, 밝은·어두운 바탕에서 같은 색이다.
// 로고 색은 테마 토큰이 아니라 그림이다 — 앱의 주 색(Coral)·형광펜(Saffron)이 바뀌어도 로고는 세 장 그대로다.
// 좌표는 랜딩 SVG 의 것
export const LOGO_SHEET = { size: 120, corner: 30, step: 32, start: 36, span: 184 } as const

export const LOGO_SHEETS = [
  { color: '#FF6B4A', opacity: 1 },
  { color: '#FFC43D', opacity: 0.92 },
  { color: '#2BA5A0', opacity: 0.92 }
] as const
