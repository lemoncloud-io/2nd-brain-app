---
name: doki-check
description: 바뀐 파일에 맞춰 CI(ci.yml·rust.yml)와 같은 검사를 로컬에서 돌리고 통과·실패를 보고한다. 커밋·PR 전, "검사 돌려", "CI 통과하나", "다 됐는지 확인" 같은 요청에. 고치는 일은 하지 않는다.
---

# Doki 로컬 CI

검사 목록의 정본은 `.github/workflows/ci.yml`·`rust.yml` 이다. 이 스킬은 바뀐 경로로 어느 묶음을 돌릴지만 정한다.

## 1. 범위 정하기

```sh
git diff --name-only origin/main...HEAD; git diff --name-only; git diff --name-only --cached
```

- **렌더러 묶음**(늘 돈다 — CI `ci` 잡이 PR 마다 돈다): 아래 2.
- **Rust 묶음**: `.github/workflows/rust.yml` 의 `paths`(크레이트·`src-tauri`·Cargo 파일·`resources`·`test`·`bindings.ts` 등)에 걸리는 파일이 바뀌었으면 3 도 돈다.
- **웹 e2e**: `src/**`·`e2e-web/**`·`playwright.web.config.ts`·`vite.web.config.ts` 가 바뀌었으면 4 도 돈다.
- 문서(`*.md`)만 바뀌었으면 2 의 `pnpm lint` 만 돌리고 끝낸다.

## 2. 렌더러 묶음 — 순서대로, 첫 실패에서 멈추지 말고 끝까지

```sh
pnpm lint          # eslint + 화면 한글 스캐너(0 이어야 한다)
pnpm typecheck
pnpm test
pnpm build:web
pnpm check:entry   # build:web 뒤에
```

## 3. Rust 묶음

먼저 `dist-web/`(2 의 build:web)과 `src-tauri/resources/git`(`node scripts/fetch-git.mjs`)이 있는지 본다 — 없으면 `/doki-setup` 2단계.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo build -p doki-mcp                      # ipc_launch.rs 가 쓴다
cargo test --workspace --locked --no-fail-fast
pnpm check:bindings                          # 명령·타입을 바꿨다면 gen:bindings 결과가 커밋돼 있어야 한다
```

`cargo test --workspace` 는 길다. 바뀐 크레이트만 먼저 `cargo test -p <크레이트>` 로 돌려 빨리 보고, 커밋 전에 전체를 한 번 돌린다.

## 4. 웹 e2e

```sh
pnpm test:e2e
pnpm test:e2e:stray   # 남은 e2e dev 서버 0
```

부하가 높으면 무관한 spec 이 흔들린다. 실패한 spec 은 단독으로 다시 돌려 가린다:
`pnpm exec playwright test -c playwright.web.config.ts e2e-web/specs/<파일>.spec.ts`. 단독에서도 실패하면 진짜 실패다.

## 보고

| 묶음 | 명령 | 결과 |
| ---- | ---- | ---- |

한 줄씩 PASS/FAIL. FAIL 은 마지막 오류 줄을 그대로 붙인다. 돌리지 않은 묶음은 "건너뜀 — <이유>" 로 적는다.
고치는 것은 사용자가 시킬 때만 한다. `pnpm lint` 의 prettier·eslint 자동 수정은 바뀐 파일에만 `pnpm exec prettier --write <파일>`·`pnpm exec eslint --fix <파일>` 로 하고(`pnpm format` 은 레포 전체를 다시 쓴다) 고친 파일을 보고한다.
