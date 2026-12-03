---
type: decision
title: Tauri·Rust 이행 전 미검증 전제 네 가지를 스파이크로 판정한다
date: 2026-11-30
sources:
  - scripts/fetch-git.mjs
  - crates/doki-git/src/lib.rs
  - crates/doki-git/tests/bundled_git.rs
  - crates/doki-clip/src/lib.rs
  - crates/doki-clip/tests/corpus.rs
  - scripts/export-clip-corpus.test.ts
  - crates/doki-engine/src/protocol.rs
  - crates/doki-engine/src/claude.rs
  - crates/doki-engine/tests/claude_control.rs
  - crates/doki-web/src/lib.rs
  - crates/doki-web/examples/web_spike.rs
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

## B — 변환기 (판정: 통과, HWP 는 크레이트를 바꿔 통과·실물 미판정)

코퍼스는 `scripts/export-clip-corpus.test.ts` 가 Electron 판 테스트 빌더로 만든 합성 문서 8건과 그 JS 변환 결과다
(`test/fixtures/corpus/`, 실물 문서는 없다). 한글 PDF 는 이 PC 의 Chrome 이 한글 글꼴을 심어 찍은 보통 PDF 다.
판정은 markdown 표기를 덜고 공백을 접고 NFC 로 맞춘 글의 글자 단위 정규화 레벤슈타인 유사도 0.95 이상 + 첫 블록이 남는가
(`cargo test -p doki-clip --test corpus -- --nocapture` 가 표를 찍는다). raw 는 표기까지 그대로 비교한 값이다.

| 형식 | 채택 | 코퍼스 | 유사도(raw) | 판정 |
|---|---|---|---|---|
| pdf | `pdf_oxide` 0.3.78(MIT/Apache-2.0) | sample.pdf · plan-ko.pdf(한글) | 1.0000(1.0000) · 0.9898(0.9898) | 통과 — 한글 PDF 는 제목 뒤 줄바꿈 하나가 빠져 제목과 첫 문단이 붙는다(글자는 다 있다) |
| hwp | 직접 구현(`cfb` 0.16 + `flate2`, 한컴 5.0 레코드) | minutes.hwp | 1.0000(1.0000) | 통과 — `hwpers` 0.5 는 기각: PARA_HEADER(0x42)를 SectionDefine 으로 읽어 첫 문단(제목)을 버린다(0.9724, 첫 블록 누락) |
| hwpx | 직접 구현(`zip` + `roxmltree`, Electron 판과 같은 걷기) | weekly.hwpx | 1.0000(1.0000) | 통과 |
| docx | 직접 구현(`zip` + `roxmltree`, mammoth+turndown 모양) | report.docx | 1.0000(1.0000) | 통과 |
| xlsx | `calamine` 0.39(MIT) | budget.xlsx | 1.0000(1.0000) | 통과 |
| pptx | 직접 구현(`zip` + `roxmltree`, Electron 판과 같은 걷기) | deck.pptx | 1.0000(1.0000) | 통과 |
| web | `legible` 0.5(Apache-2.0, Readability 판) + `htmd` 0.7(Apache-2.0, turndown 판) | garden.html | 0.9671(0.8444) | 통과 — 차이는 표기: htmd 는 표를 GFM 표로 남기고(turndown 은 칸마다 문단), legible 은 제목과 같은 첫 `<h1>` 을 뺀다 |

- 깨진 바이트는 여섯 형식 모두 패닉 없이 오류로 끝나고, 압축 폭탄(32MB 상한 + 2MB)은 `ZipTooLarge` 로 멈춘다(같은 테스트 파일).
- 의존성은 전부 순수 Rust 다(`cargo tree -p doki-clip -i cc` 비어 있음) — Windows 빌드에 C 도구가 필요 없다.
- **실물 미판정**: `DOKI_CLIP_CORPUS`(실물 한글 HWP·PDF, 커밋하지 않는 로컬 폴더)가 이 PC 에 없어 합성 문서로만 판정했다.
  특히 HWP 의 표(칸 안 문단은 문서 순서대로 한 블록씩 나오지만 GFM 표로 묶지 않는다)·그림·글상자는 실물로 봐야 한다 —
  s18 에서 실물 샘플을 받아 표 묶기를 더하고 같은 코퍼스 테스트에 행을 늘린다.

## C — Claude control protocol (판정: 통과)

모양은 `@anthropic-ai/claude-agent-sdk` 0.3.309 `sdk.mjs`(Electron 판이 쓰는 SDK)에서 옮겼고, 출처 위치(줄:열)는
`crates/doki-engine/src/protocol.rs` 주석에 있다. 실 CLI 는 이 PC 의 `claude` 2.1.332 로 한 번 돌렸다(2026-11-30).

| 항목 | 모양 | 확인 |
|---|---|---|
| CLI 인자 | `--output-format stream-json --verbose --input-format stream-json --permission-prompt-tool=stdio` | 실 CLI |
| 앱 → CLI 요청 | `{type:"control_request", request_id, request:{subtype:"initialize"\|"interrupt"\|"set_model", …}}` | 실 CLI(initialize) · 가짜(interrupt) |
| CLI → 앱 승인 질문 | `{type:"control_request", request_id, request:{subtype:"can_use_tool", tool_name, input, tool_use_id, permission_suggestions}}` | 실 CLI(request_id 는 UUID) |
| 승인 답 | `{type:"control_response", response:{subtype:"success", request_id, response:{behavior:"allow", updatedInput, toolUseID}}}` · 거절은 `{behavior:"deny", message, interrupt?, toolUseID}` | 실 CLI — 거절 문구가 모델에 그대로 가고, 허용은 파일이 실제로 써진다 |
| 모르는 요청의 답 | `{subtype:"error", request_id, error:"Unsupported control request subtype: …"}` (SDK 와 같은 문구) | 가짜 |
| 요청 거둠 | `{type:"control_cancel_request", request_id}` — 앱은 그 승인 질문을 버린다 | 가짜 |

- initialize 답의 키(2.1.332): `account, agents, analytics_disabled, available_output_styles, capabilities, claude_code_version,
  commands, current_permission_mode, …, models, output_style, pid, sandbox_enabled, session_state` — 앱은 `commands` 만 의존한다.
- 통합 테스트는 가짜 CLI(`test/fixtures/fake-claude/control/claude`)로 한다: 짝짓기를 request_id 로만 하고, 모양이 틀린 답
  (`toolUseID`·`updatedInput`·`message` 빠짐)은 오류 result 로 끝낸다 — `cargo test -p doki-engine --test claude_control`.
  실 CLI 기록은 `DOKI_REAL_CLAUDE=1 cargo test -p doki-engine --test claude_control -- --ignored --nocapture`(haiku 두 턴, 비용이 든다).
- 틀린 id 로 답하면 CLI 는 짝을 못 찾아 그 답을 버리고 턴이 멈춘다 — 엔진은 묻지 않은 id 의 답을 쓰지 않고 `UnknownRequest` 로 돌려준다.
  승인 답이 `permission_timeout`(기본 10분) 안에 없으면 `interrupt:true` 거절을 보내고 턴을 실패로 끝낸다(플랜 Failure Modes).
- 끄기는 입력을 닫고 2초 기다린 뒤 프로세스 그룹째 SIGKILL — 도구가 띄운 손주 프로세스까지 남지 않는다(unix).
  Windows 는 CLI 자신만 죽인다: 손주 정리(Job Object)와 `claude.cmd`(npm 설치본) 띄우기는 s15 채팅 세션에서 한다.
- GOTCHA: CLI 가 바뀌면 모양이 바뀔 수 있다. 실 CLI 기록 테스트를 CLI 큰 버전이 바뀔 때 다시 돌린다.

## D — 웹 탭 (판정: 자식 webview 로 통과 — mac arm64 실측, Windows 미판정)

`cargo run -p doki-web --example web_spike` 가 창 하나에 앱 webview(창 전체)를 깔고 그 위 문서 자리에 웹 탭 자식 webview
(`Window::add_child`, tauri 2.13.0 `unstable`)를 겹쳐 띄운 뒤, 127.0.0.1 에 띄운 작은 서버의 페이지로 여섯 요구를 재서
`target/web-spike/report.json` 에 남긴다(2026-11-30, macOS arm64). 정책·캡처 코드는 `crates/doki-web/src/`.

| 요구 | mac arm64 실측 | Windows | 판정 |
|---|---|---|---|
| web-overlay | 앱 webview 위 (240,60) 740×620 에 자식 webview 가 떠 페이지를 그림. 보고된 위치·크기가 준 값과 같고 `hide()`·`show()` 가 오류 없이 돈다. 앱 webview 는 그대로 살아 있다 | 미판정 | 통과(mac) |
| web-session | 같은 `profile_identifier`(`WEB_STORE_ID`) 를 준 두 탭이 쿠키를 같이 씀(`cookie=[sid=doki-123]`). 다른 식별자 탭은 `cookie=[]`, 같은 주소를 연 앱 webview 의 `document.cookie` 도 빈칸 — 웹 탭 로그인이 앱 화면과 섞이지 않는다 | 미판정 — WebView2 profile(런타임 101+) | 통과(mac) |
| web-permission | 카메라·마이크(`getUserMedia`)·위치는 3초 안에 답이 없어 부여되지 않음, 알림은 `denied`. 권한 핸들러(`deny_permission`)는 한 번도 불리지 않았다 — 번들이 아닌 실행 파일이라 WebKit 이 UI delegate 까지 가지 않는다 | 미판정 | 통과(부여 안 됨) — 단 시간 초과는 거절이 아니다: `deny_permission` 은 아직 어느 OS 에서도 불린 적이 없다. s29 는 번들 앱에서 mac·Windows 각각 핸들러가 불려 거절하는 것을 보아야 끝난다(필수) |
| web-navigation | 직접 이동과 302 리다이렉트 모두 `doki-evil://` 를 `on_navigation` 이 막음(`is_web_url`), `file:///etc/hosts` 는 WebKit 이 핸들러 전에 막음. 페이지는 원래 주소에 남는다. `window.open` 은 `on_new_window` 가 받아 거절(s29 에서 새 탭으로 연다) | 미판정 | 통과(mac) |
| web-outerhtml | `Webview::eval_with_callback("document.documentElement.outerHTML")` 가 원격 페이지에 IPC 를 열지 않고 html 을 돌려줌. 단 페이지 world 에서 돌아 페이지가 `outerHTML` getter 를 바꿔 두면 가짜를 받는다(실측 `<html>fake</html>`) — Electron 판은 격리 world 라 안 속았다 | 미판정 | 통과(읽기) · 약점 기록 — s29 에서 mac `WKContentWorld` 로 읽기를 시도하고, 안 되면 담기 글은 페이지가 꾸밀 수 있는 입력으로 다룬다(어차피 신뢰하지 않는 글) |
| web-capture | `png_of`(WKWebView `takeSnapshot`, dou-app `crates/capture` 에서 옮김)가 44,083 B PNG(1480×1240, 2배율)를 냄. 다른 탭에 가려진 탭도 제 내용을 찍는다 — 화면 기록 권한이 필요 없다 | 미판정 — WebView2 `CapturePreview` 코드는 있으나 이 PC 에서 컴파일되지 않는다 | 통과(mac) |

- 앱 IPC 차단: 웹 탭 페이지에 `__TAURI_INTERNALS__` 객체는 있지만 앱 명령 `spike_secret` 은 `not allowed` 로 거절된다(원격 주소에
  capability 가 없다). 대조군 — 같은 명령을 로컬 앱 주소(`tauri://localhost`) webview 에서 부르면 닿는다. 막힌 까닭이 원격 주소다.
  (`event.emit` 거절은 mock context 에 event 플러그인이 없어서라 근거로 쓰지 않는다.)
  s29 는 웹 탭 라벨·원격 주소를 어떤 capability 에도 넣지 않는다(플랜 Failure Modes "원격 페이지가 앱 IPC 에 닿음").
- 저장 구역: `profile_identifier` 는 macOS 14 이상에서만 따로 선다 — 그 아래에서 wry 는 말없이 기본 구역을 쓴다(앱 webview 와 같은 구역,
  쿠키는 origin 별이라 앱 화면 데이터가 사이트로 새지는 않는다). 최소 macOS 버전은 s26 패키징에서 정한다.
- 판정에 따라 웹 탭은 **자식 webview** 로 짓는다(플랜 Decisions 웹 탭 — 별도 창은 쓰지 않는다).
- Windows 여섯 행은 이 PC 에서 잴 수 없다. s04 Windows CI 에서 `doki-web` 컴파일을 확인하고, s29 e2e 를 Windows 에서 한 번 돌려 이 표의
  Windows 칸을 채운다 — 그 전에는 "로그인 유지가 한쪽에서만 됨" 위험이 열려 있다. s04 Windows CI 의 `doki-web` 빌드는
  s29 시작 조건이다(`win.rs` 의 `webview2-com`·`windows` 버전이 tauri 가 고른 wry 와 맞는지도 그때 본다).