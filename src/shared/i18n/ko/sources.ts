// 지식 관리의 자료 구역과 위키화 탭 — 자료 넣기·기다리는 목록·위키 초안 실행
// (renderer views/sources-section.tsx · pages/ClipSection.tsx · pages/IngestSection.tsx)
export const sources = {
  title: '자료 넣기',
  intro:
    '위키로 만들 자료(파일이나 웹 페이지 주소)를 넣어 주세요. AI가 읽고 위키 페이지 초안을 쓰고, 승인 탭에서 고른 것만 위키에 들어가요.',
  waitingTitle: '위키 초안을 기다리는 자료',
  goIngest: '위키 초안 만들러 가기',
  /** 누른 뒤 가운데 화면은 그대로라 "눌렀나?" 가 됐다 — 일어난 곳을 말한다 */
  goIngestHint: '오른쪽 칸의 위키 초안에서 시작해 주세요 →',
  waitingEmpty: '기다리는 자료가 없어요. 위에서 파일이나 웹 페이지 주소를 넣으면 여기에 모여요',
  backToAdd: '자료 넣기로 올라가기',
  clip: {
    types: '메모·텍스트와 PDF·한글·오피스 문서',
    failed: '넣지 못했어요',
    adding: '넣는 중…',
    drop: '파일은 여기에 끌어다 놓거나 골라 주세요',
    pick: '파일 고르기',
    urlLabel: '웹 페이지 주소',
    urlPlaceholder: '웹 페이지 주소 https://…',
    fetching: '넣는 중…',
    fetch: '넣기',
    urlHint: '주소를 붙여 넣고 Enter나 넣기를 눌러 주세요',
    added: (name: string): string => `자료로 넣었어요: ${name.replace(/\.[^.]+$/, '')}`,
    clearResults: '결과 지우기'
  },
  ingest: {
    succeeded: '위키 초안을 마쳤어요. 승인에서 페이지를 읽고 위키에 넣어 주세요',
    syncNeeded: (reason: string): string =>
      `${reason} 팀 변경을 아직 받지 못했어요. 그대로 시작하면 팀이 고친 것과 겹칠 수 있어요 — 먼저 다시 받기를 권해요.`,
    startFailed: '위키 초안 만들기를 시작하지 못했어요',
    running: (elapsed: string): string => `위키 초안 만드는 중 · ${elapsed} 지남`,
    cancelFailed: '멈추라는 요청을 보내지 못했어요',
    canceling: '중지하는 중…',
    cancel: '중지',
    pressAgain: ' — 다시 눌러 주세요',
    toReview: '승인으로',
    withoutSync: '그대로 시작',
    retrySync: '다시 받기',
    retry: '다시 시도',
    explain: (n: number | null): string =>
      `${n === null ? '넣어 둔 자료를' : `넣어 둔 자료 ${n}개를`} AI가 읽고 위키 페이지 초안을 써요. 몇 분 걸리고 구독 사용량을 써요. 초안은 승인에서 고른 것만 위키에 들어가요.`,
    start: (n: number | null): string =>
      n === null ? '위키 초안 만들기' : `자료 ${n}개로 위키 초안 만들기`,
    progress: (total: number, done: number, pages: number): string =>
      `자료 ${total}개 중 ${done}개 초안 마침 · 페이지 초안 ${pages}개`,
    waiting: '기다리는 자료',
    raw: '자세히 — 도움을 청할 때 보여 주세요',
    processShow: '과정 보기',
    processHide: '과정 접기',
    processLabel: '위키 초안 과정',
    sourceState: {
      waiting: '기다리는 중',
      writing: 'AI가 쓰는 중',
      done: '초안 마침',
      empty: '만들 페이지가 없었어요',
      failed: '초안을 쓰지 못했어요',
      skipped: '이미 넣은 내용이라 건너뛰었어요'
    },
    /** titles — 쉼표로 이은 페이지 초안 제목 */
    sourcePages: (titles: string): string => `페이지 초안: ${titles}`,
    liveTitle: 'AI가 지금 쓰는 글',
    liveEmpty: 'AI가 자료를 읽고 있어요. 쓰기 시작하면 여기에 보여요',
    emptyTitle: '초안으로 만들 자료가 없어요',
    emptyBody:
      '먼저 글·문서·웹 페이지를 넣어 주세요. 채팅에 파일을 끌어다 놓아도 돼요. 넣은 자료를 AI가 읽고 위키 페이지를 만들어요'
  }
}
