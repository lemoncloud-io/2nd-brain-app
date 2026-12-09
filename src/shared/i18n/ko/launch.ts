import { josa } from '../../josa'

// 보관함이 선언한 미니앱(코드 이름 launch·tools) 열기 — 채팅 입력칸 "열기" 단추·실행 확인·켜는 중·못 엶. 저장 구조 이름(viewers.yml·run·포트)은
// 화면에 내지 않고 "자세히" 에만 둔다
export const launch = {
  offer: (title: string): string => `${josa(title, '을/를')} 바로 열 수 있어요`,
  open: '열기',
  openLabel: (title: string): string => `${title} 열기`,
  confirmTitle: (title: string): string => `${josa(title, '을/를')} 실행할까요?`,
  byAgent: 'AI가 이 보관함의 미니앱을 열려고 해요.',
  byButton: '이 보관함에 들어 있는 미니앱이에요.',
  confirmBody:
    '보관함에 담긴 프로그램을 이 컴퓨터에서 실행해요. 믿을 수 있는 보관함일 때만 실행해 주세요 — 미니앱이 바뀌면 다시 물어봐요.',
  command: '실행할 명령',
  folder: (folder: string): string => `폴더: ${folder}`,
  run: '실행',
  cancel: '취소',
  starting: (title: string): string => `${josa(title, '을/를')} 켜는 중…`,
  firstRun: '처음 켤 때는 필요한 파일을 받느라 몇 분 걸릴 수 있어요',
  close: '닫기',
  failed: (title: string): string => `${josa(title, '을/를')} 열지 못했어요`,
  windowFailed: '미니앱 창을 열지 못했어요 — 다시 열어 주세요',
  /** 사이드바 "미니앱" 화면(views/tools-view) */
  view: {
    title: '미니앱',
    description: '보관함에 들어 있는 미니앱을 열어요 — 처음 켤 때는 실행할지 먼저 물어봐요',
    reload: '새로 불러오기',
    empty: '이 보관함에는 열 수 있는 미니앱이 없어요',
    emptyHint: '보관함을 만든 사람이 미니앱을 넣어 두면 여기에 보여요',
    viaChat: '채팅으로 열기',
    viaChatHint: 'Doki가 바로 켤 수 없는 미니앱이에요 — 여는 말을 채팅에 넣어 AI에게 맡겨요',
    appsIn: (title: string): string => `${title} 안의 앱`
  },
  problem: {
    unknown: '이 보관함에 그런 미니앱이 없어요 — 보관함을 새로 받은 뒤 다시 열어 주세요',
    noRun: '이 미니앱은 Doki가 켤 수 없어요 — AI에게 여는 방법을 물어봐 주세요',
    busy: '이미 여는 중이에요 — 잠시 기다려 주세요',
    programMissing:
      '미니앱을 켜는 데 필요한 프로그램(Node.js)이 없어요 — 설치한 뒤 다시 열어 주세요',
    exited: '미니앱이 켜지다 멈췄어요 — 자세히를 확인하고 다시 열어 주세요',
    timeout: '미니앱이 너무 오래 응답하지 않아 껐어요 — 다시 열어 주세요',
    stopped: 'Doki를 닫느라 미니앱을 껐어요',
    changed: '확인하는 사이 미니앱이 계속 바뀌었어요 — 보관함 받기가 끝난 뒤 다시 열어 주세요',
    spawnFailed: '미니앱을 켜지 못했어요 — 다시 열어 주세요',
    tooLarge: '미니앱 파일이 너무 커서 확인할 수 없어요 — 만든 사람에게 알려 주세요',
    other: '미니앱 설정이 잘못돼 열 수 없어요 — 만든 사람에게 알려 주세요'
  }
}
