---
type: research
title: Doki 를 iOS·iPadOS·Android 로 옮길 수 있는가 — 막는 것 세 가지와 두 갈래
date: 2026-12-03
sources:
  - crates/doki-git/src/lib.rs
  - crates/doki-git/src/git.rs
  - crates/doki-engine/src/claude.rs
  - crates/doki-chat/src/codex.rs
  - crates/doki-github/src/auth.rs
  - crates/doki-web/src/lib.rs
  - src-tauri/src/web.rs
  - src-tauri/src/lib.rs
  - src-tauri/tauri.conf.json
---

<!-- ui-hangul-ignore: 조사 기록 문서 -->

# Doki 모바일 포팅 조사

읽기 전용 조사다. 코드는 바꾸지 않았고 모바일 타깃 빌드도 돌리지 않았다. 기준 커밋은 `85b7884`(PR #7 머지)다.
"미확인"은 1차 출처로 확인하지 못한 것이다.

## 결론

**옮길 수는 있다. 그러나 지금 데스크톱 판을 그대로 빌드하는 방식으로는 안 된다.** 막는 것은 세 가지다.

1. **AI 엔진** — 위키화·채팅은 사용자 PC 의 `claude`·`codex` CLI 를 자식 프로세스로 띄운다
   (`crates/doki-engine/src/claude.rs:159`, `crates/doki-chat/src/codex.rs:186`). 모바일 기기에는 이 CLI 가 없다.
   iOS 는 다른 프로그램을 실행하는 길 자체가 막혀 있다(아래 근거).
2. **git** — 볼트의 모든 변경은 번들 git CLI(dugite) 로 한다. `crates/doki-git/src/lib.rs:49` `host_target()` 은
   `darwin-arm64`·`win32-x64` 밖에서는 `"unsupported"` 다. 이 위에 vault·ingest·review·lint·verify·github 가 얹혀 있다.
3. **자식 webview(웹 탭)** — `src-tauri/src/web.rs:157` `add_child` 는 Tauri `unstable` 기능이다. 모바일에서 된다는 문서는 없고,
   tauri 2.4.0 의 webview 플러그인은 모바일에서 "Webview API not available on mobile" 로 거절한다(스니펫, 최신 버전 미확인).

그래서 갈래는 둘이다.

| 갈래 | 모바일 앱이 하는 일 | 엔진·git | 장점 | 비용 |
|---|---|---|---|---|
| **A. 데스크톱에 붙는 클라이언트** | 읽기·검색·채팅·승인 화면 | 데스크톱 Doki(호스트)가 그대로 돌린다. 모바일은 원격으로 부른다 | 엔진·git 재작성이 없다. AGB·MCP 와 방향이 같다(호스트가 능력 층) | 호스트 PC 가 켜져 있어야 한다. 원격 연결(인증·NAT 넘기)이 새로 필요하다 |
| **B. 혼자 도는 모바일 앱** | 전부 | git 을 libgit2 로, 엔진을 Claude API 직접 호출로 바꾼다 | 호스트 없이 돈다 | git·엔진 두 층을 다시 만든다. API 키를 어디에 둘지(자체 백엔드 또는 사용자 키) 정해야 한다. CLI 가 쥐던 도구 루프를 Doki 가 가져야 한다 |

권고: **A 를 먼저 하고 B 는 그 위에 단계적으로 얹는다.** A 의 원격 접점(호스트의 MCP·명령)은 B 에서도 쓸 수 있고,
B 의 순수 로직 크레이트(아래 A 판정)는 A 에서도 모바일 쪽에 실을 수 있다. 결정은 사용자가 한다.

## 플랫폼 근거

| 질문 | 답 | 출처 |
|---|---|---|
| Tauri 2 가 모바일을 지원하나 | iOS·Android 를 타깃으로 둔다 | https://v2.tauri.app/start/ |
| 모바일에서 여러 창 | 2026-03-23 `dev` 에 머지된 PR #14484 로 열렸다(iOS scenes, Android Activity embedding). 릴리스 판 포함 여부는 미확인 | https://github.com/tauri-apps/tauri/pull/14484 |
| 모바일에서 자식 webview | 지원 문서 없음. 메인테이너는 네이티브 뷰 안에 Tauri 뷰를 넣는 것은 다른 아키텍처가 필요하다고 답했다 | 위 PR, https://docs.rs/crate/tauri/2.4.0/source/src/webview/plugin.rs |
| shell 플러그인 | Android·iOS 는 "Only allows to open URLs via `open`" — 프로세스 실행·sidecar 불가 | https://v2.tauri.app/plugin/shell/ |
| updater | 설정이 `#[cfg(desktop)]` 로 한정 — 모바일은 스토어 배포 | https://v2.tauri.app/plugin/updater/ |
| 커스텀 URI scheme(`vault://`·`doki-app://`) | 모바일 동작 문서 없음(미확인). Android 는 `.localhost` 꼴 URL 을 쓴다는 릴리스 노트가 있다 | https://v2.tauri.app/release/core/ |
| iOS 가 다른 코드를 실행하나 | App Store Review Guideline 2.5.2: "...nor may they download, install, or execute code which introduces or changes features or functionality of the app, including other apps." 번들 실행 파일 fork/exec 금지의 OS 수준 원문은 미확인 | https://developer.apple.com/app-store/review/guidelines/ |
| Android 가 번들 바이너리를 실행하나 | Android 10+: "Untrusted apps that target Android 10 cannot invoke `execve()` directly on files within the app's home directory." APK 안 `jniLibs` 의 `lib*.so` 로 싣는 우회는 알려져 있으나 공식 확인 안 됨 | https://developer.android.com/about/versions/10/behavior-changes-10 |
| 모바일 git | libgit2(git2-rs) 가 현실적 후보. Apple 타깃은 SecureTransport. Android 빌드·push 는 미확인. gitoxide 는 `push` 가 "still need work" | https://github.com/rust-lang/git2-rs, https://github.com/GitoxideLabs/gitoxide/blob/main/crate-status.md |
| Claude 를 모바일에서 | Messages API 직접 호출(HTTPS)은 된다. Agent SDK 는 Claude Code 네이티브 바이너리를 싣는 Node 용이라 모바일 언급이 없다. Messages API 의 MCP connector(베타)는 원격 HTTP MCP 서버를 붙인다(stdio 불가) | https://code.claude.com/docs/en/agent-sdk/typescript, https://platform.claude.com/docs/en/agents-and-tools/mcp-connector |

## 크레이트 판정

A = 그대로 모바일 빌드 가능(순수 로직), B = `cfg` 로 일부를 빼면 가능, C = 데스크톱 전용(모바일은 호스트를 부르거나 다시 만든다).
판정은 `Cargo.toml` 과 rg 근거다. 실제 모바일 컴파일은 하지 않았다.

| 크레이트 | 판정 | 근거 |
|---|---|---|
| doki-settings | A | 의존이 serde·specta 뿐 |
| doki-wiki | A | 순수 파싱·검색. `specta-typescript` 는 빌드 도구라 정식 의존에서 빼면 깔끔하다 |
| doki-miniapp(2026-12-09 지움) | A | serde·percent-encoding 뿐 |
| doki-verify | B | 로직은 순수, doki-git 의존 |
| doki-review | B | 로직은 순수, doki-git 의존 |
| doki-ingest | B | doki-git·doki-engine 의존. 위키화 실행은 엔진이 필요하다 |
| doki-lint | B | 정적 린트는 순수, AI 점검은 엔진 필요 |
| doki-note | B | doki-clip·engine·git·ingest 의존 |
| doki-clip | B | 문서 변환은 순수 Rust(zip·calamine·pdf_oxide 등). 모바일 빌드·크기는 미검증 |
| doki-diagnostics | B | `#[cfg(unix)]` 분기는 iOS·Android 에서도 켜진다 |
| doki-vault | B | `notify` 파일 감시는 iOS 샌드박스 밖·Android SAF 경로에서 의미가 없다 |
| doki-github | B | REST(ureq)는 순수. 토큰 저장(`crates/doki-github/src/auth.rs:51`)이 `cfg(any(target_os = "macos", windows))` 라 모바일 토큰 저장소가 비어 있다 — iOS Keychain·Android Keystore 어댑터가 필요하다 |
| doki-git | C | 번들 git 실행(`git.rs:312`), `host_target()` 두 타깃뿐 |
| doki-engine | C | claude·codex CLI 실행(`claude.rs:159` 등), 프로세스 종료 분기 |
| doki-chat | C | `codex app-server` 자식 프로세스(`codex.rs:186`). 대화 저장은 순수라 전송 층만 나누면 B 로 내릴 수 있다 |
| doki-cli | C | CLI 설치·탐지·키체인 `security` 명령 |
| doki-mcp | C | stdio MCP 서버 실행 파일, claude·codex 에 MCP 등록 |
| doki-web | C | 자식 webview(`add_child`), macOS·Windows 네이티브 분기 |
| src-tauri | C → B | updater·`rfd`(파일 대화상자)·`trash`·앱 메뉴·여러 창·자식 webview 를 `cfg(desktop)` 로 가르면 B. `bundle.targets` 에 ios·android 가 없다(`tauri ios init`·`tauri android init` 필요) |

모바일 빌드가 의심되는 의존: `nix`(iOS 도 unix 라 켜진다), `notify`, `keyring`, `trash`, `rfd`, `tauri-plugin-updater`, `tauri` `unstable`, ureq 의 TLS 크로스 컴파일, doki-clip 의 문서 변환 크레이트.

## 화면(렌더러)

지금 렌더러는 넓은 데스크톱 창을 전제로 한다.

- 창 최소 폭 1040(`src-tauri/tauri.conf.json` `minWidth`), 사이드바·문서·채팅 3열과 드래그 폭 조절
- 좌우 분할(`views/wiki/split-pane.tsx`)
- 마우스 hover 로 뜨는 링크 미리보기·트리 행 동작
- Cmd+K 등 키보드 단축키, 우클릭·끌기 의존 트리
- CodeMirror 6·mermaid·three 의 터치 동작은 미검증

iPad 는 넓은 화면이라 3열을 줄여 쓸 여지가 있다. iPhone·Android 폰은 화면 구성을 따로 만들어야 한다.

## 미팅 STT 와 겹치는 것

온디바이스 전사 후보는 모바일과 데스크톱이 같다.

- Apple SpeechAnalyzer/SpeechTranscriber: iOS 26.0 이상. 지원 로케일은 런타임에 확인한다. 한국어 지원은 제3자 글만 있다(미확인)
  — https://developer.apple.com/documentation/speech/speechtranscriber
- whisper.cpp: iOS(Metal·Core ML 인코더)·Android 예제가 있다. 한국어는 다국어 모델이 지원하는 것으로 알려져 있다(미확인)
  — https://github.com/ggml-org/whisper.cpp

## 확인하려면 먼저 할 PoC

1. **크레이트 모바일 컴파일** — A·B 크레이트를 `aarch64-apple-ios`·`aarch64-linux-android` 로 `cargo check`. 실패 의존 목록을 실측한다.
2. **커스텀 URI scheme** — `vault://` 로 볼트 파일을 모바일 webview 에 싣는 최소 앱.
3. **원격 호스트 연결(갈래 A)** — 데스크톱 Doki 의 명령·MCP 를 같은 네트워크의 iPad 에서 부르는 최소 경로와 인증.
4. **libgit2 push(갈래 B)** — iOS·Android 에서 clone·commit·push 를 GitHub 토큰으로.

## 정할 것

- 갈래 A(클라이언트) 와 B(단독) 중 무엇을 첫 목표로 하나. 권고는 A.
- 첫 모바일 기기: iPad(넓은 화면, 3열을 줄여 재사용) 를 먼저 할지, 폰까지 한 번에 할지.
- 모바일 배포 경로: App Store·Play 스토어, 또는 TestFlight·내부 테스트까지만.
- 이 조사는 doki 안정(v0.2.0 + 1주 실사용) 뒤의 일이다. 그 전에는 설계·PoC 만 한다.
