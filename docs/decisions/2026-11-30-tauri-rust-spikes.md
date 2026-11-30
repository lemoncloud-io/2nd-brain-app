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
