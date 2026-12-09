// 병합 전 검증 결함마다 무엇을 고칠지(shared/wiki/verify-defect.ts)
export const verifyDefect = {
  tabIndent:
    '페이지 맨 위 정보 칸 모양이 달라요(줄 앞에 탭이 있어요). 그 페이지를 열어 탭을 띄어쓰기로 바꿔 주세요',
  duplicateKey:
    '페이지 맨 위 정보 칸에 같은 이름이 두 번 있어요. 그 페이지를 열어 하나만 남겨 주세요',
  listUnderValue:
    '페이지 맨 위 정보 칸에서 값이 있는 항목 아래에 목록이 붙어 있어요. 그 페이지를 열어 둘 중 하나만 남겨 주세요',
  frontmatter: '페이지 맨 위 정보 칸을 읽지 못했어요. 그 페이지를 열어 모양을 확인해 주세요',
  nextActionJoined: '다음 할 일 한 줄에 여러 개가 붙어 있어요. 한 줄에 하나씩 나눠 주세요',
  nextActionLong: '다음 할 일 한 줄이 너무 길어요. 자세한 내용은 본문으로 옮겨 주세요',
  nextActionShape:
    '다음 할 일은 한 칸에 묶거나 여러 줄에 걸쳐 쓰지 말고, 한 줄로 쓰거나 줄마다 하나씩 목록으로 써 주세요',
  memoryMissing: 'AI가 남겨야 할 보관함 메모가 없어요. 위키 초안을 다시 만들어 주세요',
  memoryLong: 'AI가 남긴 보관함 메모가 너무 길어요. 위키 초안을 다시 만들어 주세요',
  memoryRepeated:
    'AI가 남긴 보관함 메모에 같은 줄이 여러 번 있어요. 위키 초안을 다시 만들어 주세요',
  memoryLineLong: 'AI가 남긴 보관함 메모의 한 줄이 너무 길어요. 위키 초안을 다시 만들어 주세요',
  runLogMissing: '이번 진행 기록이 남지 않았어요. 위키 초안을 다시 만들어 주세요',
  originalChanged: '원본 파일이 바뀌었어요. 원본은 고칠 수 없으니 그 변경을 되돌려 주세요',
  fallback: '페이지를 열어 문제를 확인해 주세요'
}
