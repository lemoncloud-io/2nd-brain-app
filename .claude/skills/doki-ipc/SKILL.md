---
name: doki-ipc
description: 렌더러가 부를 Rust 명령(IPC)을 새로 만들거나 인자·결과·실패 종류를 바꾼다 — Rust 명령 → 바인딩 생성 → 어댑터 → AppApi 타입 → 이름 목록 → 시험까지. "새 IPC", "Rust 명령 추가", "window.api 에 메서드 추가" 같은 요청에.
---

# 새 IPC 하나 잇기

규칙 정본은 `CLAUDE.md § 아키텍처` 의 **IPC** 문단이다. 이 스킬은 순서와 빠뜨리기 쉬운 곳만 짚는다.
시작 전에 같은 도메인의 기존 명령 하나를 끝까지 읽어 모양을 맞춘다(예: `src-tauri/src/commands/team_repo.rs` ↔ `src/renderer/src/lib/tauri-api/team-repo.ts`).

## 순서

1. **도메인 로직** — 창·대화상자를 모르는 일은 `crates/<도메인>` 에 둔다. `src-tauri` 는 상태·설정에 묶어 명령으로 내놓기만 한다.
2. **Rust 명령** — `src-tauri/src/commands/<도메인>.rs` 에 `<도메인>_<동사>` 이름으로 쓴다.
   - `#[tauri::command]` + `#[specta::specta]`, 오가는 타입은 `specta::Type` 을 derive 한다.
   - 실패는 문장이 아니라 **종류**로 낸다: `#[serde(tag = "kind", rename_all = "kebab-case")]` enum. 원문(경로·외부 오류)은 `detail` 필드에.
     Rust 에 화면용 한글 문자열을 쓰지 않는다 — `pnpm lint` 스캐너가 막는다.
   - `src-tauri/src/lib.rs` `specta_builder` 의 `collect_commands![…]` 에 더한다.
   - 푸시 이벤트가 있으면 `lib.rs` `events` 와 `src/renderer/src/lib/tauri-api/events.ts` 에 같은 문자열을 둔다.
3. **바인딩 생성** — `pnpm gen:bindings` → `src/shared/ipc/bindings.ts`. 이 파일은 손으로 고치지 않는다(settings 가 편집을 막는다).
4. **화면 타입** — `src/shared/ipc-contract.ts`·`src/shared/ipc/*.ts` 의 `AppApi` 에 메서드를 더한다. 바인딩 타입을 그대로 내보내지 말고
   화면이 볼 모양으로 정한다 — 같은 도메인의 기존 결과 타입을 따른다(예: `src/shared/ipc/github.ts` `CreateTeamRepoResult`).
5. **어댑터** — `src/renderer/src/lib/tauri-api/<도메인>.ts` 에서 `commands.<이름>` 을 부르고, 실패 kind 를 `switch` 로 사전 문장으로 바꾼다(`getT()` — 모듈 최상단 상수에 담지 않는다).
   새 문장은 `/doki-text` 로 ko·en 사전에 더한다. 어댑터 객체 끝의 `satisfies Pick<AppApi, …>` 에 새 이름을 더한다.
6. **목록 두 곳** — `lib/tauri-api/app-api-names.ts` `APP_API_NAMES` 에 이름(빠지면 typecheck 가 막는다), 새 어댑터 파일이면 `lib/tauri-api/index.ts` `PORTED` 에 펼친다.
7. **가짜 백엔드** — 화면이 이 명령을 부르면 `e2e-web/app/fake-backend.ts` `handlers` 에 같은 명령 이름으로 가짜 응답을 더한다(없으면 웹 e2e 가 오류로 센다).
8. **시험**
   - 어댑터: `lib/tauri-api/<도메인>.dom.test.ts`(`mockIPC`) — 성공 1개 + kind 마다 문장 1개.
   - Rust: 크레이트 단위 테스트, 명령을 끝까지 볼 필요가 있으면 `src-tauri/tests/ipc_<도메인>.rs`(가짜 CLI·번들 git — `CLAUDE.md § 테스트 인프라`).
9. **확인** — `/doki-check`(Rust 묶음 포함). `pnpm check:bindings` 가 초록이어야 하고, 생성된 `bindings.ts` 를 같은 커밋에 싣는다.

## 바꾸기만 할 때

인자·결과·kind 를 바꾸면 3·5·7·8 을 다시 돈다. 명령을 지우면 `collect_commands`·`AppApi`·`APP_API_NAMES`·가짜 백엔드·어댑터에서 모두 지우고
`git grep <옛 이름>` 0건을 확인한다.
