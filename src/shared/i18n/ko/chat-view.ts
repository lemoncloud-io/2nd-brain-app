import { josa } from '../../josa'

// 채팅 칸 — 탭 띠·머리글·지표 줄·승인 카드·변경 카드·고친 곳 검토·대화 목록·입력칸 칩(renderer views/chat)
export const chatView = {
  // 답 턴 — 실행 단계 접힘 줄 · 참고한 페이지 칩 앞 글 · 다음 행동 카드의 한 줄 설명
  turn: {
    steps: (count: number): string => `${count}단계 실행`,
    elapsedHint: '질문을 보낸 뒤 답이 끝날 때까지 걸린 시간',
    underSecond: '1초 안에 끝남',
    looked: '참고한 페이지',
    actionHints: {
      ingest: '넣어 둔 자료로 위키 페이지 초안을 써요',
      review: 'AI가 쓴 페이지를 보고 위키에 넣을지 정해요',
      lint: '끊긴 링크·빠진 페이지·모순을 찾아요',
      clip: '파일이나 웹 글을 보관함에 넣어요',
      graph: '페이지가 어떻게 이어졌는지 지도로 봐요',
      open: '질문에 적은 문서를 가운데에 열어요'
    }
  },
  /** `back` = 그 탭으로 돌아가는 단추 글자(참고한 페이지 머리의 "← 채팅으로") */
  tabs: {
    chat: { label: '채팅', back: '채팅으로' },
    peek: { label: '참고한 페이지', back: '참고한 페이지로' },
    ingest: { label: '위키 초안', back: '위키 초안으로' },
    history: { label: '기록', back: '기록으로' }
  },
  tabsLabel: '채팅 칸',
  /** 승인 초안을 읽는 동안의 참고한 페이지 탭 이름 */
  draftTab: '초안 읽기',
  dot: { running: '진행 중', answering: '답 오는 중', unseen: '새 답' },
  collapse: '채팅 칸 접기',
  newConversation: '새 대화',
  history: '지난 대화',
  /** 머리 종 — 답 끝 소리 대화상자를 연다(알림 목록이 아니다) */
  bell: '답 끝 소리',
  bellOn: '답 끝 소리 — 켜짐',
  bellOff: '답 끝 소리 — 꺼짐',
  /** 쓸 때 받는 작은 조각을 못 받았을 때 그 자리의 단추 */
  partRetry: '다시 불러오기',
  /** 답 끝 소리 대화상자(components/agent-sound.tsx) */
  sound: {
    title: '답 끝 소리',
    detail: '답이 끝났을 때 날 소리를 골라요. 이 컴퓨터에만 저장돼요.',
    group: '소리 고르기',
    chirp: '짧은 소리',
    twoTone: '두 음 소리',
    play: (name: string): string => `${name} 들어 보기`,
    mute: '끄기',
    later: '나중에',
    save: '저장'
  },
  /** 입력칸 아래 맨 아래 줄 — 모델·묻는 방식·대화 사용량 고리(views/chat/chat-bottom-menus.tsx) */
  bottom: {
    model: (ai: string): string => `AI와 모델 — 지금 ${ai}`,
    modelMenu: '모델 고르기',
    defaultModel: '기본 모델',
    modelsLoading: '모델 목록을 읽는 중…',
    modelsFailed: '모델 목록을 읽지 못했어요',
    modelSaveFailed: '모델을 바꾸지 못했어요',
    effortMenu: '생각 깊이',
    defaultEffort: '기본 깊이',
    effortSaveFailed: '생각 깊이를 바꾸지 못했어요',
    /** CLI 단계 이름(low…max)을 화면 말로 — 모르는 단계는 그대로 */
    effortName: (level: string): string =>
      ({
        off: '생각 안 함',
        minimal: '아주 얕게',
        low: '얕게',
        medium: '보통',
        high: '깊게',
        xhigh: '더 깊게',
        max: '가장 깊게'
      })[level] ?? level,
    changeAi: '설정에서 AI 바꾸기',
    mode: (mode: string): string => `묻는 방식 — 지금 ${mode}`,
    modeMenu: '묻는 방식',
    modeSaveFailed: '묻는 방식을 바꾸지 못했어요',
    ring: (percent: number): string => `대화가 ${percent}% 찼어요`,
    ringOnly: '대화 사용량 보기',
    card: '대화·계정 사용량',
    contextTitle: '대화 찬 정도',
    contextUnknown: '대화가 찬 정도는 아직 몰라요',
    accountTitle: '계정 사용량',
    limit5h: '5시간 한도',
    limit7d: '이번 주 한도',
    limitScoped: (name: string): string => `${name} 주간 한도`,
    refills: (when: string): string => `${when} 뒤 다시 채워짐`,
    moreInSettings: '설정에서 더 보기',
    modelNow: (model: string): string => `쓰는 모델 ${model}`
  },
  memoryHint: 'AI가 한 번에 기억할 수 있는 양 중 이 대화가 쓴 비율이에요. 차면 대화를 줄여 주세요',
  memory: (percent: number): string => `기억 ${percent}%`,
  usageHint: '계정 사용량 — 쓴 비율, 괄호 안은 다시 채워지기까지 남은 시간',
  usageReread: '사용량 다시 보기',
  permission: { fold: '접기', more: '자세히', allow: '허용', deny: '거절' },
  hunk: {
    done: '고친 곳을 다 봤어요',
    line: (n: number): string => `${n}번째 줄`,
    keep: '그대로 두기',
    undo: '되돌리기',
    removed: '지운 줄',
    added: '더한 줄',
    readFailed: '고친 곳을 읽지 못했어요',
    undoFailed: '되돌리지 못했어요',
    loading: '고친 곳을 읽는 중…'
  },
  change: {
    label: '이 답이 바꾼 파일',
    created: '만들었어요',
    edited: '고쳤어요',
    state: {
      undone: '되돌렸어요',
      kept: '그 뒤에 고친 내용이 있어서 되돌리지 않았어요'
    },
    reviewClose: '검토 접기',
    review: '검토',
    marks: '바뀐 곳',
    open: '열기',
    interrupted: '지난 답이 중간에 끊겼어요 — 그때까지 쓴 파일이에요',
    undoing: '되돌리는 중…',
    undo: '되돌리기',
    undone: '이 답이 쓴 것을 되돌렸어요',
    nothingUndone: '되돌린 것이 없어요 — 모두 그 뒤에 고쳐졌어요',
    pruned: '되돌릴 기록이 지워졌어요'
  },
  list: {
    title: '대화',
    empty: '아직 대화가 없어요',
    renameLabel: '대화 이름',
    answering: '답하는 중',
    confirmDelete: (title: string): string => `${title} 지우기 확인`,
    delete: '지우기',
    cancelDelete: '지우기 취소',
    cancel: '취소',
    rename: (title: string): string => `${title} 이름 바꾸기`,
    remove: (title: string): string => `${title} 지우기`
  },
  chips: {
    openTitle: (rel: string): string => `보고 있는 문서 ${rel}의 본문을 이 질문에 붙여요`,
    remove: (title: string): string => `${title} 떼기`,
    commands: '빠른 명령',
    mentions: '붙일 문서',
    skillsLoading: '빠른 명령을 불러오는 중…',
    // 문서에서 고른 글 칩(2026-12-08)
    removeQuote: '고른 글 떼기',
    quoted: '고른 글',
    askSelection: '채팅에 묻기',
    askSelectionHint: '고른 글을 다음 질문에 실어요'
  },
  thread: {
    slashWait: (command: string): string =>
      `답이 끝나면 ${josa(command, '을/를')} 보낼 수 있어요 — 입력칸에 남겨 뒀어요`,
    adding: (n: number): string => `${n}개 넣는 중…`,
    fileFailed: (name: string): string => `${josa(name, '을/를')} 넣지 못했어요`,
    added: (n: number): string =>
      `자료로 ${n}개 넣었어요 — 아래 위키 초안 만들기 버튼으로 이어져요`,
    fetchingUrl: '주소의 글을 가져오는 중…',
    urlFailed: '그 주소를 넣지 못했어요'
  },
  messages: {
    scroll: '대화 스크롤',
    log: '대화',
    edit: '고쳐서 다시 묻기',
    editHint: '입력칸에 올려 고쳐서 다시 물어요',
    copy: '복사',
    regenerateHint: '이 답을 지우고 같은 질문에 새로 답해요',
    regenerate: '다시 답하기',
    save: '노트로 남기기',
    saved: (label: string): string => `${label}에 남겼어요 · 열기`,
    toBottomUnread: '새 답 보기 — 맨 아래로',
    /** 글 없이 멈춘 답 — 저장 값(STOPPED_MARK)을 화면 언어로 */
    stopped: '(멈춤)',
    toBottom: '맨 아래로',
    /** 빈 대화 — 무엇을 물을 수 있는지. 누르면 입력칸에 넣기만 한다 */
    examplesTitle: '이렇게 물어볼 수 있어요',
    // 열린 문서는 저절로 붙지 않는다 — 입력칸 위 @ 이름을 눌러야 붙는다(composer-assist)
    examplesHint: '보고 있는 문서는 입력칸 위 @ 이름을 눌러 붙여요',
    examples: [
      '넣어 둔 자료의 핵심을 세 줄로 알려 줘',
      '내 위키에서 이번 주에 바뀐 것을 정리해 줘',
      '내 위키에서 회의에 관한 페이지를 찾아 줘'
    ]
  },
  images: {
    typeError: '그림은 PNG·JPEG·GIF·WebP만 붙일 수 있어요',
    sizeError: '그림이 너무 커서 붙이지 못했어요 — 더 작게 잘라 붙여 주세요',
    countError: (max: number): string => `그림은 한 질문에 ${max}장까지 붙일 수 있어요`,
    readError: '그림을 읽지 못했어요 — 다시 붙여 넣어 주세요',
    pasted: (n: number): string => `붙인 그림 ${n}`,
    remove: (n: number): string => `붙인 그림 ${n} 빼기`,
    count: (n: number): string => `그림 ${n}장`,
    zoom: (alt: string): string => `${alt} 크게 보기`,
    close: '닫기'
  },
  composer: {
    compactPreview: (total: number, asked: number, answered: number): string =>
      `지금까지 ${total}개 메시지(질문 ${asked}·답 ${answered})를 요약해 기억해요. 요약하면 앞부분 원문은 AI가 다시 읽을 수 없어요 — 되돌릴 수 없는 이유예요.`,
    closeNotice: '알림 닫기',
    tooLong: '대화가 길어졌어요 — 주제가 바뀌었다면 새 대화를 열어 주세요. 그래야 답이 더 정확해요',
    urlOffer: '붙여 넣은 주소의 글을 자료함에 넣을 수 있어요 — 나중에 위키 초안으로 만들 수 있어요',
    urlClip: '자료로 넣기',
    urlAsk: '그냥 묻기',
    ingest: '위키 초안 만들기',
    retry: '다시 묻기',
    assistCount: (n: number): string => `고를 수 있는 것 ${n}개 — 위아래 화살표로 골라요`,
    placeholderRunning: '답하는 중… Enter를 누르면 멈춰요',
    placeholderWaiting: '위 카드에서 허용이나 거절을 골라 주세요',
    // 한 줄(28자) 안 — @·/ 가 무엇을 하는지 풀어 쓴다(2026-12-07 처음 쓰는 사람)
    placeholder: '질문이나 자료 · @ 문서 붙이기 · / 빠른 명령',
    input: '질문 입력',
    pick: '문서 고르기',
    pickHint: '입력칸에 @를 넣어 보관함 문서를 골라 붙여요',
    attach: '더하기',
    attachHint: '글·문서·메모를 자료로 넣어요 — 파일을 입력칸에 끌어다 놓아도 돼요',
    attachMenu: '더하기 메뉴',
    attachFiles: '자료로 넣기',
    attachImages: '그림 붙이기',
    quickCommands: '빠른 명령',
    quickCommandsBusy: '빠른 명령은 입력칸을 비운 뒤에 쓸 수 있어요 — 명령이 질문 전체가 돼요',
    stop: '중지',
    stopHint: '답 중지',
    send: '질문',
    sendHint: '보내기 (Enter · 줄 바꿈은 Shift+Enter)',
    compactHint: '대화 줄이기 — AI가 앞부분을 요약해서 기억해요',
    compact: '대화 줄이기',
    compactTitle: '대화를 줄일까요?',
    compactDetail:
      'AI가 이 대화의 앞부분을 짧게 요약해 기억해요. 열린 문서나 다른 대화는 건드리지 않아요. 요약 한 번에 구독 사용량이 조금 들고, 되돌릴 수 없어요. 화면에 보이는 대화는 그대로 남아요.',
    keep: '그대로 두기',
    compactConfirm: '줄이기'
  },
  session: {
    listFailed: '대화 목록을 읽지 못했어요',
    compactedBy: (before: number, after: number): string =>
      ` — ${before}%에서 ${josa(`${after}%`, '으로/로')} 줄었어요`,
    compacted: (howMuch: string): string =>
      `대화를 줄였어요${howMuch}. AI는 앞부분을 요약해서 기억하고, 위의 대화는 그대로 남아요`,
    compactedByAi: 'AI가 앞부분을 요약으로 바꿨어요 — 위의 대화는 그대로 남아요',
    answerFailed: '답을 받지 못했어요',
    rereadFailed: '대화를 다시 읽지 못했어요',
    openFailed: '대화를 열지 못했어요',
    compactBusy: '답하는 중이에요. 답이 끝난 뒤 다시 눌러 주세요',
    compactFailed: '대화를 줄이지 못했어요',
    askFailed: '질문을 보내지 못했어요',
    regenerateFailed: '다시 답하게 하지 못했어요',
    stopFailed: '답을 멈추지 못했어요',
    saved: '노트로 남겼어요',
    saveFailed: '답을 남기지 못했어요',
    undoFailed: '되돌리지 못했어요',
    renameFailed: '대화 이름을 바꾸지 못했어요',
    removeFailed: '대화를 지우지 못했어요',
    permissionFailed: '답을 보내지 못했어요'
  }
}
