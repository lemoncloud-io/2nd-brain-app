---
name: doki-text
description: 화면 문구(버튼·안내·오류 문장)를 새로 쓰거나 고친다 — ko·en 사전, 화면 말 표, 조사·복수, 한글 스캐너 예외까지. 화면에 보이는 글을 넣거나 바꾸는 모든 작업, "문구 수정", "번역 추가", "pnpm lint 가 한글 리터럴로 실패" 같은 요청에.
---

# 화면 문구 쓰기

규칙 정본: `CLAUDE.md § 화면 문구`, 단어 고르기는 `DESIGN.md § 화면 말`(한국어)·`§ 영어 화면`(영어 대응). 쓰기 전에 그 두 절을 읽는다.

## 순서

1. **말 고르기** — 사용자는 CLI·git·frontmatter 를 모른다. `vault`·`merge`·`raw/`·`orphan` 같은 저장 구조 이름 대신 `DESIGN.md § 화면 말` 표의 말을 쓴다.
   실패 문장 = 무엇이 안 됐나 + 다음 할 일 하나. 원문(경로·엔진 오류)은 문장에 넣지 않고 "자세히"(`detail`)에 남긴다.
2. **사전에 넣기** — 정본은 `src/shared/i18n/ko/<영역>.ts`. 같은 키를 `en/<영역>.ts` 에 넣는다(`typeof ko` 라 키·인자가 어긋나면 typecheck 가 막는다).
   - 인자가 있으면 함수로: `myAccount: (login: string | null): string => …`.
   - 조사는 ko 함수 안에서 `josa(word, '을/를')`(`src/shared/josa.ts`), 영어 복수는 en 함수 안에서.
   - 새 영역 파일이면 `ko/index.ts`·`en/index.ts` 둘 다에 등록한다.
3. **읽기** — 컴포넌트는 `useT()`, 콜백·이펙트·어댑터는 `getT()`(renderer `lib/i18n`), shared 헬퍼는 `currentT()`.
   모듈 최상단 상수에 `getT()` 결과를 담지 않는다 — 언어를 바꿔도 옛 말이 남는다.
4. **Rust 실패** — Rust 는 문장을 만들지 않는다. 새 실패면 Rust 에 kind 를 더하고 어댑터 `switch` 에서 사전 문장으로 바꾼다(`/doki-ipc` 5단계).
5. **예외(한글을 그대로 둘 곳)** — 볼트에 남는 글(씨앗·run-log·커밋·PR 본문·충돌 파일 이름)과 AI 프롬프트만.
   TS 는 그 줄이나 바로 위 줄에 `// ui-hangul-ignore: <사유>`, Rust 는 파일 머리 `//! ui-hangul-ignore: <사유>` 또는 다음 문장 앞 `// ui-hangul-ignore: <사유>`.
   화면 문구를 예외로 숨기지 않는다.
6. **확인** — `pnpm lint`(끝줄 `ui-hangul: 0 literals`)·`pnpm typecheck`·`pnpm test`(`src/shared/i18n/*.test.ts` 가 사전을 본다).
   문구가 e2e spec 의 선택자(`getByText`)에 걸려 있으면 `git grep` 으로 찾아 spec 도 고친다 — 가능하면 `getByTestId` 로 바꾼다.

## 하지 말 것

- 컴포넌트·어댑터에 한글 리터럴 직접 쓰기.
- en 사전에 한국어를 임시로 복사해 두기 — 용어는 `DESIGN.md § 영어 화면` 대응표로 옮긴다.
