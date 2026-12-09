---
type: decision
title: 다음 할 일은 ErrorNote 단추로 내고, 못 받은 화면 조각은 자리마다 다른 길과 새 import 로 회복한다
date: 2026-12-07
sources: [lemoncloud-io/doki-app#18, lemoncloud-io/doki-app#17, DESIGN.md]
---

# 다음 할 일은 ErrorNote 단추로 내고, 못 받은 화면 조각은 자리마다 다른 길과 새 import 로 회복한다

## Context

`DESIGN.md` 는 실패가 세 가지를 갖추라고 한다: 무엇이 안 됐는지(`toUserError`), 다음 할 일 하나, 접어 둔 원문.
2026-12-07 UX·UI 점검의 행을 고치면서(lemoncloud-io/doki-app#18) 그 규칙을 화면에 어떻게 싣는지와,
`lazyPart` 로 처음 쓸 때 받는 조각이 받는 중·못 받았을 때 어떻게 보일지를 정했다(lemoncloud-io/doki-app#17 포함).
목표는 개발을 모르는 사람이 실패나 빈 화면에서 막히지 않는 것이다.

## Decisions

- **다음 할 일은 `ErrorNote` 의 `action` 단추로 낸다.** 사전 문장을 덧붙이지 않는다 — `toUserError` 가 " — 원인" 을
  붙이므로 문장을 덧붙이면 두 겹이 된다. 실패 줄은 원문을 "자세히" 로 접고 단추를 하나씩 낸다
  (다시 저장·새로 불러오기·다시 되돌리기·다시 로그인 등).
- **AI 점검 실패는 어댑터(`lib/tauri-api/lint.ts`)가 reject 한다.** `SemanticLintResult` 에 failed 를 더하지 않는다.
  화면에 reject → `ErrorNote` 경로가 이미 있고, AppApi 결과 모양이 바뀌지 않는다.
  - `unparsed` 는 진짜 못 읽은 답(끊김·알아볼 수 없음)에만 쓴다. 로그인·사용량·연결·보관함·바쁨은 그 사전 문장으로 reject 한다.
  - Rust 명령 거절이 아닌 오류는 "저장하지 못했어요" 로 바꾸지 않고 넘긴다 — 그렇게 바꿔 뜨던 결함을 스크린샷 QA 가 찾았다.
- **못 받은 조각의 모습은 `lazyPart` 셋째 인자로 자리마다 받는다.** 다시 받기 상태를 `lazyPart` 가 쥐고 있기 때문이다.
  - 못 받으면 다음 마운트는 실패한 lazy 대신 새로 `import()` 한다.
  - 자리별 모습: 채팅 답은 평문으로 남는다. 편집기는 "읽기로 돌아가기" 를 준다.
    그래프는 그리기(3D) 실패일 때 보관함 대신 그리기·앱 다시 열기를 안내한다.
  - 기본 동작(못 받음 화면 + 다시 불러오기)은 그대로다.
  - 못 받은 까닭은 `reportRenderError` 로 앱 기록(main.log)에 남긴다. 대체 모습으로 넘어간 조각이 설치본에 흔적을
    남기지 않던 것을 마무리 리뷰가 Important 로 짚었다.
- **"불러오는 중" 한 줄은 200ms 가 지나도 안 끝날 때만 채운다**(lemoncloud-io/doki-app#17).
  - 앱 파일은 PC 안에 있어 보통 몇 ms 면 받는다. 바로 띄우면 한 줄이 번쩍였다 사라졌다.
  - 알림 자리(`role="status"`)는 처음부터 두고 글만 늦게 채운다. 화면 읽기 프로그램은 채워진 글을 읽는다.

## Rejected

- 편집기 못 받음 화면의 Esc — 넣지 않았다. "읽기로 돌아가기" 단추가 나가는 길이고, Esc 는 옆 칸 닫기 단축키와 겹친다.
- 승인 되돌리기에서 어댑터가 사유 문장을 준 실패(`reasonMessage`)에 "다시 되돌리기" — 내지 않는다. 그 문장에 할 일이
  이미 들어 있다(PR 이 "2026-12-02 결정" 이라 적었다). 알 수 없는 예외에만 단추를 낸다.
- 문서 이름 바꾸기 실패에 "다시 저장" — 내지 않는다. 글은 이미 저장됐고, 다시 저장해도 이름 바꾸기는 풀리지 않는다.

## Open

- 설치본(Tauri)의 WebView 가 실패한 `import()` 를 기억하는지는 웹 e2e 로 볼 수 없다. 기억하면 다시 불러오기도 같은
  실패를 낸다. 설치본에서 확인해야 한다(unverified).
- 실제 창에서 "불러오는 중" 깜빡임이 보였는지는 재지 않았다. 받는 시간이 짧다는 전제만으로 고쳤다(unverified).
- 시작하기 GitHub 로그인·예시 글의 실패 화면은 스크린샷을 찍지 못했고 vitest 로만 확인했다.
- "2026-12-02 결정" 의 원 기록은 이 저장소의 `docs/decisions/` 에 없다(unverified).

## Provenance

- PR: lemoncloud-io/doki-app#18 (merge commit `076f4dc`) — commits `ff87e1b`, `3976068`, `7b437da`, `f90e607`,
  `0edef14`, `5e74b74`, `c307739`
- PR: lemoncloud-io/doki-app#17 (merge commit `e5d7e61`) — commit `200d2e4`
- sources: 두 PR 의 본문(§ Auto-decided · 넘긴 것·남은 것 · 검증)과 커밋 메시지, `DESIGN.md` § 화면 말
