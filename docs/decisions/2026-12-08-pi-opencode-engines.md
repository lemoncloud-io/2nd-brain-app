---
type: decision
title: pi·OpenCode 를 셋째·넷째 엔진으로 붙이고, ollama 로컬 모델은 앱이 감지해 실행마다 덧씌운다
date: 2026-12-08
sources:
  - crates/doki-engine/src/pi.rs
  - crates/doki-engine/src/opencode.rs
  - crates/doki-engine/src/local.rs
  - crates/doki-chat/src/pi.rs
  - crates/doki-chat/src/opencode.rs
  - crates/doki-cli/src/models.rs
  - crates/doki-cli/src/local.rs
  - src/renderer/src/components/start/engine-connect.tsx
  - src/renderer/src/views/engine-section.tsx
---

# pi·OpenCode 를 셋째·넷째 엔진으로 붙이고, ollama 로컬 모델은 앱이 감지해 실행마다 덧씌운다

## Context

엔진은 Claude·Codex 둘뿐이었다. 자기 구독·무료 모델·로컬 모델을 쓰려는 사람을 위해 pi(1.6.1)·OpenCode(1.19.0)를 붙이고,
ollama 가 켜져 있으면 두 엔진에서 로컬 모델을 쓰게 한다. 사용자 결정(2026-12-08): 채팅은 "켜 두기", 로그인은 "확인만",
로컬 LLM 은 "앱이 자동 감지", 범위는 "AI 기능 전부".

## Decisions

- **준비 = 쓸 수 있는 모델이 있나.** 두 CLI 는 제공자마다 로그인이 따로라 `pi --list-models` · `opencode models` 목록 하나로
  준비와 모델 고르기를 같이 본다. 로그인은 앱이 띄우지 않고 터미널에 붙여 넣을 한 줄(`pi` 뒤 `/login`, `opencode auth login`)을 보인다.
  로그아웃도 터미널이다.
- **사용자 설정 파일은 쓰지 않는다.** MCP 와 로컬 모델은 실행마다 덧씌운다 — pi 는 앱 데이터 폴더의 Doki 확장(`-e`)과
  `DOKI_PI_EXTENSION` 환경 변수, OpenCode 는 `OPENCODE_CONFIG_CONTENT`. 보관함 안의 `opencode.json`·플러그인은
  `OPENCODE_DISABLE_PROJECT_CONFIG=1` 로 막는다(팀 보관함의 남의 플러그인이 내 권한으로 돈다). pi 는 `--no-approve` 로 보관함 `.pi/` 를 무시한다.
- **원샷은 읽기 전용을 도구 허용 목록으로 강제한다.** pi 는 `--tools read,grep,find,ls`(위키화는 write·edit 추가, bash 없음),
  OpenCode 는 따로 만든 `doki` 에이전트(`*: deny` 뒤 허용) — 기본 build 에이전트는 사용자 규칙이 우리 것 뒤에 붙어 이기고, 실측에서
  task 하위 에이전트가 파일을 쓰고 사용자 MCP 가 돌았다.
- **채팅은 대화마다 켜 둔다.** pi `--mode rpc`(승인은 확장의 `ctx.ui.confirm` → 승인 카드), OpenCode `opencode serve`
  (127.0.0.1, `--port 0`, 대화마다 무작위 비밀번호 Basic 인증, 프록시 우회, SSE 를 붙인 뒤 질문, 세션 id 로 거르기).
  `edits` 모드는 보관함 안 쓰기만 묻지 않는다.
- **ollama 는 상태 확인 때마다 감지한다**(`GET 127.0.0.1:11434/api/tags`, 300ms). 도구를 쓸 수 있는 모델만 `ollama/<이름>` 으로
  목록에 넣는다. 감지 결과는 앱 내부 환경 변수 `DOKI_LOCAL_MODELS` 로 실행에 건너가고, 엔진이 꺼내 지운 뒤 provider 로 덧씌운다.
  CLI 쪽 모델이 없고 로컬 모델만 있으면 모델을 안 고른 실행은 첫 로컬 모델로 돈다.

## Consequences

- 켜 둔 채팅은 열 때의 로컬 목록을 쓴다 — 대화 중에 켠 ollama 모델은 다음 대화부터(세션을 다시 열면 pi·OpenCode 대화 기억이 끊긴다).
- pi 채팅은 프로세스를 다시 띄우면 앞 대화를 잇지 않는다. OpenCode 채팅 턴에는 시간 제한이 없다(멈추기로 끝낸다).
- ollama 주소는 127.0.0.1:11434 고정(`OLLAMA_HOST` 를 읽지 않는다), 덧씌운 `ollama` provider 는 같은 이름의 사용자 provider 를 그 실행에서만 가린다.
