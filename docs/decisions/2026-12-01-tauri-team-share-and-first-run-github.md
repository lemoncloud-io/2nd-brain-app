---
type: decision
title: Tauri 판도 팀 공유·첫 실행 GitHub 보관함을 Electron 과 같은 길로 잇고, 템플릿만 lemoncloud-io/doki 로 바꾼다
date: 2026-12-01
sources:
  - docs/decisions/2026-10-22-first-run-github-template-and-solo-publish.md
  - docs/decisions/2026-11-30-electron-to-tauri-rust.md
  - crates/doki-github/src/publish.rs
  - crates/doki-github/src/repos.rs
  - src-tauri/src/commands/review.rs
  - src-tauri/src/commands/vault.rs
---

# Tauri 판도 팀 공유·첫 실행 GitHub 보관함을 Electron 과 같은 길로 잇고, 템플릿만 lemoncloud-io/doki 로 바꾼다

## Context

Tauri 판을 실제 흐름대로 점검해 보니 Electron 판에 있던 길 몇 개가 빠져 있었다. 파일 고르기·끌어 놓기는 늘 실패했고
(경로가 렌더러에서 나오지 않았다), 위키화 전 팀 받기·승인 뒤 GitHub 올리기·GitHub 로그인 첫 실행 보관함 만들기는 Electron 판에만 있었다.
이 문서는 그 길을 옮기면서 정한 것을 적는다. 이행 전체 결정은 `2026-11-30-electron-to-tauri-rust.md`, 첫 실행 흐름의 원래 결정은
`2026-10-22-first-run-github-template-and-solo-publish.md` 다.

## Decisions

- **팀 기능은 이번 이행 범위에 넣는다** — 사용자 결정(12-01): "넣어야해." 그래프 성장 재생·미니앱(2026-12-09 지움)·Codex·웹 탭도 남긴다.
- **위키화 전 받기는 Electron 계약 그대로다.** 팀 저장소가 연결된 보관함은 위키화 전에 받고, 받기가 실패하거나 25초를 넘기면
  작업 브랜치를 만들지 않고 `sync-needed` 와 실패 종류를 돌려준다. 원격이 없으면 받지 않는다.
- **승인 뒤 올리기는 구성원 수로 갈린다.** 혼자 쓰는 내 저장소는 받기 → 공개 검사 → 기본 줄기 push 이고, 구성원이 있는 팀 저장소는
  작업 브랜치 push + PR 을 열고 `.git` 아래 기억한다. 공개 저장소면 아무것도 올리지 않는다. GitHub 실패는 병합 결과를 실패로 바꾸지 않고
  사유만 얹는다.
- **팀 확인 중인 승인을 되돌리면 PR 을 먼저 닫는다.** 못 닫으면 로컬도 되돌리지 않는다. 팀 저장소 연결이 끊겼으면 닫을 곳이 없으니
  기억만 지운다. 원격 작업 브랜치 삭제는 팀에 보낸 승인일 때만 한다.
- **첫 실행 GitHub 보관함의 원본은 템플릿 저장소 `lemoncloud-io/doki` 다** — 사용자 확인(12-01). Electron 과 같은 generate + clone 이고
  템플릿 이름만 바뀐다. 템플릿이 안 보이면(404) 앱 뼈대 + 새 비공개 저장소로 만든다.
- **저장소 이름은 `doki`(겹치면 `doki-2`…, 10번까지)다.** 브랜드가 Doki 이고 옛 이름은 잔존 검사가 막는다.
  다시 누르면 기억한 같은 계정의 저장소를 새로 만들지 않고 받는다. 막 만든 저장소가 비어 보이면 3초 간격으로 모두 5번까지 받아 본다.
- **팀 리뷰 기억 파일 이름은 `.git/2nd-brain-team-reviews.json` 을 유지한다** — 이행한 보관함이 그대로 읽어야 한다.
- **Codex 승인 정책 `never` 는 유지한다.** Electron 판도 같고 범위는 sandbox 가 지킨다. 회귀가 아니다.
- **Rust 는 실패를 종류로만 낸다.** 거절된 명령의 원문은 화면이 한 번만 감싼다(감싸지 않은 어댑터의 `[object Object]` 를 없앤다).
  전달할 곳 없는 승인 응답은 조용히 끝나지 않고 실패를 돌려준다.

## Rejected

- **파일 고르기에 tauri-plugin-dialog** — 이미 쓰는 rfd 로 충분하고 새 플러그인·권한이 필요 없다.
- **놓기를 DOM drop + 파일 이름 맞추기로** — macOS 에서 경합이 나고 Windows(WebView2) 에는 HTML5 drop 이 오지 않는다. Tauri drop 이벤트의
  경로·위치로 받는 칸을 찾는다.
- **팀 리뷰 기억 파일 새 이름** — 이행 보관함 호환을 깬다.

## Open

- OS 고르기 창·Finder 끌어 놓기 자체는 사람이 확인한다(자동 점검은 앱 안 경로까지).
- Windows 배율 환경에서 놓은 위치가 맞는 칸으로 가는지 미검증.
- 트리 내부 끌어 옮기기(HTML5)는 Windows 실기 확인 전이다.
- GitHub "나중에 하기" 는 이번 실행만 기억한다(설계 그대로). start-done 옛 키 정리는 따로.

## Provenance
- session: 2026-12-01, doki-app (feat/tauri-rust)
- commits: 6c74a4d afac97b 202eff7 7c80558 a60d9f5 3610391 4fcaeb0 b963b0f
- sources: 위 frontmatter sources
