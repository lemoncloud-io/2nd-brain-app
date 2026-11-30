---
type: decision
title: Tauri·Rust 이행 전 미검증 전제 네 가지를 스파이크로 판정한다
date: 2026-11-30
sources:
  - scripts/fetch-git.mjs
  - crates/doki-git/src/lib.rs
  - crates/doki-git/tests/bundled_git.rs
---

<!-- ui-hangul-ignore: 결정 기록 문서 -->

## Context

Electron 판을 Tauri 2 + Rust 로 옮기기 전에(플랜 `.claude/20261130/PLAN-18-01-08.md`) 네 전제를 실물로 확인한다.
하나라도 기준을 못 넘으면 s04 이후를 시작하지 않는다(플랜 § Stop Conditions).

- A — 번들 git: dugite-native 아카이브가 darwin-arm64·win32-x64 둘 다 있고, 사용자 PC git 없이 돈다
- B — 변환기: Rust 크레이트가 기존 JS 변환과 같은 텍스트를 낸다
- C — Claude control protocol: `can_use_tool` 를 SDK 와 같은 모양으로 주고받는다
- D — 웹 탭: Tauri 자식 webview 로 Electron WebContentsView 기능을 낸다

## A — 번들 git (판정: 통과)

Electron 판이 쓰는 dugite 3.2.3 의 `embedded-git.json` 과 같은 릴리스 `v2.53.0-4` 로 고정했다. `scripts/fetch-git.mjs` 가
sha256 을 대조하고 Git Credential Manager 를 뺀 뒤 `src-tauri/resources/git/<target>/` 에 푼다(커밋하지 않는다).
크기는 2026-11-30 이 PC(macOS arm64)에서 `node scripts/fetch-git.mjs --all` 뒤 `du -sk` 로 잰 값이다.

| target | 주소 | 실측 크기(압축 / 풀었을 때) | 라이선스 |
|---|---|---|---|
| darwin-arm64 | https://github.com/desktop/dugite-native/releases/download/v2.53.0-4/dugite-native-v2.53.0-4098283-macOS-arm64.tar.gz | 62,348,987 B / 38,848 KiB | GPL-2.0(git) — 아카이브에 LICENSE 파일 없음, 고지는 앱이 싣는다(s25) |
| win32-x64 | https://github.com/desktop/dugite-native/releases/download/v2.53.0-4/dugite-native-v2.53.0-4098283-windows-x64.tar.gz | 47,119,821 B / 117,120 KiB | GPL-2.0(git) — 아카이브 `LICENSE.txt` |

- darwin-arm64 `git --version` 은 PATH 에 시스템 git 이 없는 상태(`PATH=/nonexistent`, 부모 환경 미상속)에서 돈다 —
  `cargo test -p doki-git --test bundled_git`. win32-x64 실행 확인은 Windows CI(s04 rust 워크플로)에서 같은 테스트로 한다.
- 번들이 없으면 `GitError::BundleMissing` — 시스템 git 으로 떨어지지 않는다(Electron 판은 설치 전 체크아웃에서만 시스템 git 을 썼다).
- mac 풀었을 때 38MB 는 Electron 판 `node_modules/dugite/git`(148MB, 내장 명령이 복사로 풀림)보다 작다 — tar 의 링크가 남는다.
  Windows 114MB 는 `mingw64` 전체(문서·perl 포함)라 s25 에서 `mingw64/share/doc` 등을 더 덜어낼 여지가 있다.
- 남은 일: mac 공증 때 번들 git 안의 실행 파일도 Developer ID 로 서명한다(s25, 플랜 Failure Modes).
