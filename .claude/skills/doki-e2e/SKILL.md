---
name: doki-e2e
description: 웹 e2e(Playwright, e2e-web/) spec 을 쓰거나 고치거나 실패를 가린다 — 가짜 백엔드 위에서 렌더러 화면을 훑는다. "e2e 추가", "화면 시험", "playwright 실패" 같은 요청에. 렌더러 단위 시험은 vitest(*.dom.test.tsx).
---

# 웹 e2e

구조 정본: `CLAUDE.md § 테스트 인프라` 의 웹 e2e 항목. 렌더러를 브라우저(설치된 Google Chrome)에서 `mockIPC` 가짜 백엔드 위에 띄운다 — Rust·실제 AI 프로그램은 돌지 않는다.

## 쓰기

1. 비슷한 spec 하나를 먼저 읽는다(`e2e-web/specs/*.spec.ts`, 짧은 예: `doc-menu.spec.ts`).
2. 시작은 늘 `const watched = await openApp(page, 'fresh' | 'ready')`, 끝은 `await expectClean(page, watched)`(페이지·콘솔 오류 0).
   - `fresh` = AI 프로그램이 없는 첫 실행, `ready` = 연결·보관함이 끝나 위키화를 기다리는 자료 하나(`e2e-web/app/fake-backend.ts` `WorldName`).
3. 화면 이동은 `e2e-web/specs/helpers.ts` 의 함수(`goTo`·`openDoc`·`openChatTab`·`revealInTree` …)로만 한다. 셸 구조가 바뀌면 helpers 만 고친다.
   필요한 이동이 없으면 helpers 에 함수를 더한다 — spec 안에서 셸을 직접 더듬지 않는다.
4. 선택자는 `getByTestId` 를 먼저 쓴다. 화면 문구(`getByText`)는 사전이 바뀌면 깨진다. 컴포넌트에 `data-testid` 가 없으면 더한다.
5. 화면이 부르는 명령의 가짜 응답이 없으면 `fake-backend.ts` `handlers` 에 명령 이름(바인딩의 `commands` 키)으로 더한다 — 타입은 `Handlers` 가 바인딩에서 맞춘다.
6. 시험 이름은 한국어로 "무엇이 어떻게 된다" 한 문장(기존 spec 과 같게).

## 돌리기

```sh
pnpm exec playwright test -c playwright.web.config.ts e2e-web/specs/<파일>.spec.ts   # 한 파일
pnpm test:e2e && pnpm test:e2e:stray                                              # 전체 + 남은 dev 서버 0
```

dev 서버는 5176(`e2e-web/vite.config.ts`)을 쓴다. 다른 세션이 그 포트를 쥐고 있으면 실패한다 — `lsof -i :5176` 로 본다.

## 실패 가리기

1. 실패 spec 을 단독으로 다시 돌린다. 단독에서 통과하면 부하로 흔들린 것이다 — 그렇게 보고하고 spec 은 고치지 않는다.
2. 단독에서도 실패하면 `test-results-web/` 의 trace·스크린샷을 본다(`pnpm exec playwright show-trace <zip>`).
3. `expectClean` 실패는 화면 오류다. `fake backend: <명령> is not faked` 는 가짜 응답이 없다는 뜻이다 — 쓰기 5번.
   `not-ported: <이름>` 은 `window.api` 에 아직 옮기지 않은 메서드다(`lib/tauri-api/index.ts` `PORTED`).
