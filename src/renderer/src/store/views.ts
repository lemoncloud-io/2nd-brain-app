// 중앙 자리가 그릴 수 있는 것들 — 탭·기록·사이드바가 같이 쓴다.
// store 안에 따로 둔다: 탭이 뷰 이름을 알아야 하고, workbench 는 탭을 알아야 해서 한 파일에 두면 고리가 된다.

import { getT } from '../lib/i18n'

/**
 * 중앙 자리 — 문서 하나, 웹 페이지 하나, 지식 관리 한 페이지, 보관함 도구 목록, 처음 여는 사람의 시작하기, 사용 안내, 홈(최근 보관함·계정).
 * 채팅은 뷰가 아니라 옆 칸이다(`chatOpen`). 설정도 뷰가 아니라 셸 위 대화상자다(`settingsOpen`, 2026-12-08)
 */
export type ViewId = 'start' | 'doc' | 'web' | 'knowledge' | 'tools' | 'guide' | 'home'

/** 뷰 이름 — 사이드바·탭·리더의 ← 버튼이 같이 쓴다 */
export const viewLabel = (id: ViewId): string => getT().views[id]
