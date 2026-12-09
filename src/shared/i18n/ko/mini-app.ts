// 보관함 미니앱 — 지식 관리 "미니앱" 구역. 저장 구조 이름(.doki/apps·manifest·dist)은 화면에 내지 않고 "자세히" 에만
export const miniApp = {
  title: '미니앱',
  description:
    '보관함에 담긴 작은 앱을 별도 창에서 열어요 — 미니앱은 내 문서와 이 앱의 기능에 닿지 못해요',
  open: '열기',
  openLabel: (title: string): string => `${title} 열기`,
  opening: '여는 중…',
  loading: '미니앱을 찾는 중…',
  empty: '이 보관함에는 미니앱이 없어요',
  emptyHint: '미니앱을 받았다면 만든 사람이 알려 준 자리에 넣고 새로 불러와 주세요',
  reload: '새로 불러오기',
  loadFailed: '미니앱 목록을 읽지 못했어요 — 새로 불러와 주세요',
  broken: '열 수 없는 미니앱',
  brokenHint: '앱 파일이 잘못돼 열 수 없어요 — 만든 사람에게 다시 받아 주세요',
  details: '자세히',
  missing: '미니앱을 찾지 못했어요 — 목록을 새로 불러와 주세요',
  openFailed: '미니앱 창을 열지 못했어요 — 다시 열어 주세요',
  problem: {
    missing: '앱 설명 파일이 없어요',
    tooLarge: '앱 설명 파일이 너무 커요',
    notJson: '앱 설명 파일을 읽지 못했어요',
    version: '이 앱이 모르는 형식이에요 — 앱을 최신 버전으로 업데이트해 주세요',
    badId: '폴더 이름이 규칙에 맞지 않아요',
    idMismatch: '폴더 이름과 앱 이름이 달라요',
    badTitle: '앱 이름이 비었거나 너무 길어요',
    badEntry: '시작 화면 자리가 잘못됐어요',
    entryMissing: '시작 화면 파일이 없어요',
    noDist: '앱 화면 파일이 없어요',
    unsupportedPermission: (name: string): string =>
      `아직 지원하지 않는 권한(${name})을 달라고 해요`,
    notInside: '앱 파일이 보관함 밖을 가리켜요'
  }
}
