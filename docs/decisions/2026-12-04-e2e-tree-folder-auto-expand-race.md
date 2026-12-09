---
type: learning
title: 트리 폴더를 한 번 읽고 누르는 e2e 헬퍼는 앱의 자동 펴기와 겹쳐 폴더를 도로 접는다 — 펴진 채로 남을 때까지 누른다
date: 2026-12-04
sources: [lemoncloud-io/doki-app#16, lemoncloud-io/doki-app#13, e2e-web/specs/helpers.ts]
---

# 트리 폴더를 한 번 읽고 누르는 e2e 헬퍼는 앱의 자동 펴기와 겹쳐 폴더를 도로 접는다 — 펴진 채로 남을 때까지 누른다

## Context

main(`181792d`)과 lemoncloud-io/doki-app#15 의 `ci` 에서 웹 e2e `vault.spec` 이 재시도까지 4번 모두 실패했다.
실패 화면에서는 INDEX 탭이 열려 있고 `wiki` 폴더가 접혀 있었다. lemoncloud-io/doki-app#16 이 원인을 찾아 헬퍼만 고쳤다.

## Findings

- 원인은 시험이 낡은 값을 읽은 것이다. 앱 동작의 문제가 아니다 — 사람 눈에는 펴진 상태가 먼저 그려진다.
- 순서는 이렇다.
  1. 앱은 처음 연 문서(INDEX)를 감싼 폴더를 스스로 편다.
  2. lemoncloud-io/doki-app#13(화면을 처음 쓸 때 받기) 이후 문서 화면을 늦게 받는다. 느린 러너에서는 자동 펴기가
     헬퍼 `revealInTree` 가 `aria-expanded` 를 읽은 직후에 일어난다.
  3. 헬퍼는 접혀 있다고 읽었으니 폴더를 누른다. 그 클릭이 이미 펴진 폴더를 도로 접는다.
- 순서를 강제한 재현: 문서 화면 묶음을 늦추고 읽기 → INDEX 열림 → 누르기 순서로 돌리면 `before=false after=false`
  다(폴더가 접힌다).
- 로컬에서는 옛 헬퍼도 통과한다. 빨강의 근거는 CI 실패 기록과 위 재현이다.

## Decisions

- `revealInTree` 는 폴더마다 `expect(...).toPass()` 안에서 "접혀 있으면 누르고, `aria-expanded="true"` 를 1초
  기다린다" 를 펴진 채로 남을 때까지 되풀이한다(`e2e-web/specs/helpers.ts`). 시험만 바뀌고 앱은 그대로다.
- 일반화: 앱이 스스로 바꿀 수 있는 토글 상태를 한 번 읽고 그 값으로 누르면 안 된다. 원하는 최종 상태를
  단언하며 다시 시도한다.

## Open

- 검증: 로컬에서 `vault.spec` 을 문서 화면 지연(0~400ms 무작위)과 함께 20회 돌려 모두 통과했다. 초록은
  lemoncloud-io/doki-app#16 의 CI 로 확인한다고 PR 이 적었다 — 그 CI 결과는 이 문서에서 다시 보지 않았다(unverified).

## Provenance

- PR: lemoncloud-io/doki-app#16 (merge commit `aed9395`), commit `dd6d797`
- sources: lemoncloud-io/doki-app#16 본문과 커밋 메시지, lemoncloud-io/doki-app#13
