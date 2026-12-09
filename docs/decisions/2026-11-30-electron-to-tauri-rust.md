---
type: decision
title: 2nd-brain 앱을 Electron 에서 Tauri 2 + Rust 로 옮겨 Doki 로 낸다 — 셸과 main 은 Rust, 렌더러는 그대로
date: 2026-11-30
sources:
  - Cargo.toml
  - src-tauri/tauri.conf.json
  - src-tauri/capabilities/default.json
  - vite.web.config.ts
  - .github/workflows/rust.yml
  - docs/decisions/2026-11-30-tauri-rust-spikes.md
---

## Context

Electron 판은 설치본이 무겁고(Chromium·Node 동봉) main 로직이 Node 에 묶여 있다. 앱 이름을 Doki 로 바꾸며
가벼운 셸로 옮기기로 했다. 옮기기 전에 막힐 수 있는 네 가지를 스파이크로 먼저 쟀다 — 번들 git(A), 문서 변환(B),
Claude CLI 승인 프로토콜(C), 웹 탭(D). 판정은 `docs/decisions/2026-11-30-tauri-rust-spikes.md`.

## Decision

| 갈래 | 고른 것 | 근거 |
|---|---|---|
| 레포 | 이 레포를 이어서 쓴다(이름은 doki-app 으로 바꾼다) | 이력·Releases·서명 CI 를 그대로 쓴다 |
| Rust 범위 | 셸과 main 로직 전부 Rust, 렌더러(React)는 재사용 | 가벼움. 순수 TS 로직(검색·린트·그래프·검증)도 Rust 로 옮긴다 |
| 문서 변환 | Rust, 포맷별 코퍼스 게이트(유사도 0.95 이상) | 스파이크 B |
| v1 범위 | 기존 기능 전부 + 미니앱(2026-12-09 지움 — `2026-12-08-chat-launches-vault-tools.md`) + PR 리뷰, Claude·Codex 둘 다, 보관함 MCP 서버(읽기 전용) | 화면 기반은 이 레포 렌더러 |
| 플랫폼 | macOS arm64 · Windows x64 | 기존 배포 대상과 같다 |
| 이행 방식 | 같은 레포에서 병행하다 기능이 같아지면 Electron 을 지운다. 중간 빌드는 내지 않는다 | 전달은 한 번에 |
| git | 번들 git CLI(dugite-native) 하나로 전부 | gix 는 push 가 없다. 사용자 PC git 에 기대지 않는다 |
| Claude 구동 | stream-json control protocol 을 Rust 로 직접 말한다 | Node SDK 를 싣지 않는다. 스파이크 C |
| 웹 탭 | 앱 창 안의 자식 webview, 모든 웹 탭이 저장소 하나를 같이 쓴다 | 스파이크 D(mac 실측). Windows 판정은 s29 |
| Rust 구조 | 도메인별 workspace 크레이트(`crates/doki-*`) + 얇은 Tauri 앱(`src-tauri`, 크레이트 `doki`) | 명령은 `src-tauri/src/commands/<domain>.rs` 에 얇게 |
| IPC 정본 | Rust 가 정본, TS 바인딩은 생성물. 렌더러는 `window.api`(`AppApi`)를 어댑터로 계속 본다 | 렌더러를 안 고치고 백엔드만 바꾼다 |
| 렌더러 웹 빌드 | `vite.web.config.ts` → `dist-web/`. 옵션은 `electron.vite.config.ts` renderer 와 같게(테스트가 본다) | Tauri 는 일반 vite 산출물을 띄운다 |
| 테스트 | Rust 통합 테스트 + 렌더러 브라우저 e2e + 실앱 스모크 | rust CI(`.github/workflows/rust.yml`)는 macOS·Windows 에서 fmt·clippy(-D warnings)·test 를 슬라이스마다 돈다 |
| 사용자 데이터 | Tauri app_data_dir 에 새로 만든다. Electron userData(설정·대화·토큰)는 가져오지 않는다 | 볼트는 폴더라 다시 열면 된다 |
| 업데이트 | tauri updater + GitHub Releases | |
| 번들 ID | `io.lemoncloud.doki` (가정 — 서명·updater·키체인이 묶이기 전에 확인) | 랜딩 도메인과 같다 |

## 기각안

- **Node sidecar 또는 Agent SDK(TS) 동봉** — 가벼움이 이행 이유인데 Node 를 다시 싣게 된다.
- **UI 까지 네이티브로 다시 만들기** — 렌더러를 버리면 기능 동등까지 너무 멀다.
- **gix·git2 로 git 일부 대체** — gix 는 push 가 없고, 두 구현이 섞이면 실패 분류가 둘이 된다.
- **같은 레포 장기 브랜치 없이 Electron 즉시 삭제** — 기능이 같아질 때까지 지금 앱을 못 낸다.
- **웹 탭을 별도 창으로** — 스파이크 D 가 mac 에서 자식 webview 를 통과해 쓰지 않는다. Windows 에서 막히면 이 안으로 돌아간다.

## Consequences

- Tauri 앱은 지금 렌더러를 띄우기만 한다. `window.api` 어댑터가 붙는 s05 전까지 창은 비어 있다.
- 앱 창 권한은 `core:default` 하나다. 도메인 명령은 슬라이스마다 자기 권한만 더하고, fs·shell 플러그인 전체 허용과
  원격 페이지 IPC 는 `src-tauri/tests/capabilities.rs` 가 막는다.
- Electron 판 빌드·테스트(`ci.yml`)는 Electron 을 지우는 슬라이스까지 그대로 돈다.
