---
name: doki-pr
description: 작업을 커밋하고 GitHub PR 을 연다 — 자기 점검(레포 규칙) → 로컬 CI → Conventional Commit → push → PR 본문. 사용자가 /doki-pr 로 부를 때만 쓴다.
disable-model-invocation: true
argument-hint: '[PR 제목 또는 요약]'
---

# 커밋하고 PR 열기

push 와 PR 은 밖에 남는 일이다. 각 단계 결과를 보이고, 사용자가 멈추라 하면 멈춘다. **머지는 하지 않는다** — 사람이 GitHub 에서 squash 머지한다.

## 1. 브랜치

- `main` 위라면 먼저 브랜치를 딴다: `<종류>/<짧은-설명>`(예: `feat/chat-scroll`, `fix/ingest-timeout`). `main` 에 직접 커밋하지 않는다.
- 다른 세션이 같은 체크아웃을 쓰면 브랜치를 바꾸지 말고 `git worktree add ../doki-app-<설명> -b <브랜치> origin/main` 으로 따로 꺼낸다. worktree 에는 `node_modules` 를 심링크하지 않고 `pnpm install --frozen-lockfile`.
- 기준이 낡았는지 본다: `git fetch origin && git merge-base --is-ancestor origin/main HEAD && echo fresh || echo stale`. stale 이면 `git rebase origin/main` 을 제안한다.

## 2. 자기 점검 — diff(`git diff origin/main...HEAD` + 작업 트리)를 읽고 하나씩 표시

| 점검                                                                                                                                  | 어디                      |
| ------------------------------------------------------------------------------------------------------------------------------------- | ------------------------- |
| 화면 문구가 사전(ko·en)에만 있다. 컴포넌트·어댑터·Rust 에 화면용 한글 없음                                                            | `/doki-text`              |
| Rust 는 실패를 kind 로만 낸다. 문장은 어댑터가 만든다                                                                                 | `/doki-ipc`               |
| 명령·타입을 바꿨으면 `pnpm gen:bindings` 결과(`src/shared/ipc/bindings.ts`)가 같이 있다                                               | `pnpm check:bindings`     |
| 새 `AppApi` 메서드가 `app-api-names.ts`·가짜 백엔드에 있다                                                                            | `/doki-ipc` 6·7           |
| 대조 픽스처(`*-parity.json`·`contract-cases.json`·`test/fixtures/corpus/`)를 고쳤다면 Rust 동작을 일부러 바꾼 것이다 — PR 본문에 이유 | `CLAUDE.md § 명령`        |
| 기능이 바뀌었으면 `README.md § Features`·`README.ko.md § 기능` 서술을 같이 고쳤다                                                                               | `CLAUDE.md § 문서 동기화` |
| 아키텍처·명령·테스트 방법이 바뀌었으면 `CLAUDE.md` 도 고쳤다                                                                          |                           |
| 설계 결정을 내렸으면 `docs/decisions/<날짜>-<주제>.md` 를 남겼다                                                                      | 기존 기록 꼴              |
| npm 패키지는 `devDependencies` 로만 더했다                                                                                            | `CLAUDE.md § 패키지 자리` |
| 디버그 출력·임시 파일·비밀값(토큰·`.env`)이 없다                                                                                      |                           |

걸린 항목은 고치기 전에 사용자에게 보인다.

## 3. 로컬 CI

`/doki-check` 를 돈다. FAIL 이 있으면 여기서 멈추고 보고한다(부하로 흔들린 e2e 는 단독 재실행으로 가린 뒤).

변경이 크면 커밋 전에 `/doki-review` 로 새 컨텍스트 리뷰를 한 번 받는다.

## 4. 커밋

- Conventional Commits, 영어 subject 72자 이내: `feat(chat): keep scroll position after reply`. scope 는 영역 이름(`chat`·`ingest`·`review`·`settings`·`ui` …, `git log --oneline` 참고).
- 의도한 파일만 이름으로 `git add` 한다(`git add -A` 는 쓰지 않는다). 커밋 전 `git status --short` 를 보인다.
- 커밋이 여럿이면 리뷰 단위가 다를 때만 남기고 나머지는 접는다(어차피 squash 머지된다).

## 5. PR

```sh
git push -u origin HEAD
gh pr create --base main --title "<커밋 subject 와 같은 꼴>" --body-file <임시 파일>
```

본문은 `.github/PULL_REQUEST_TEMPLATE.md` 꼴을 따른다: **What**(무엇을 왜) · **How I checked**(3단계에서 실제로 돌린 명령과 결과만 체크).
화면이 바뀌었으면 전후 스크린샷을 붙이라고 사용자에게 알린다.

## 6. 끝

PR 주소와 머지 조건을 알린다: `ci` 의 `macos` 잡이 초록이어야 머지된다(브랜치 보호). Rust 쪽 경로를 바꿨으면 `rust` 잡도 초록인지 본다.
CI 결과는 `gh pr checks --watch` 로 본다.
