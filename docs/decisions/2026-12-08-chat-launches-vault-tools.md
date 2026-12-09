---
type: decision
title: 채팅에서 보관함이 선언한 로컬 도구를 Doki 가 확인 → 실행 → 도구 창으로 연다
date: 2026-12-08
sources:
  - docs/decisions/2026-11-30-electron-to-tauri-rust.md
  - crates/doki-launch/src/registry.rs
  - crates/doki-launch/src/socket.rs
  - src-tauri/src/launcher.rs
  - crates/doki-mcp/src/server.rs
  - src/shared/launch-match.ts
---

# 채팅에서 보관함이 선언한 로컬 도구를 Doki 가 확인 → 실행 → 도구 창으로 연다

## Context

보관함(예: knowledge)에는 뷰어·리뷰 도구 같은 로컬 웹 도구가 있고, 스킬 frontmatter 의 `viewer:` 블록이 그 목록을
`projects/knowledge-viewer/viewers.yml` 로 만든다. 그런데 실행 명령은 어디에도 없어서 Doki 채팅에서 "볼트 뷰어 띄워줘" 라고 해도
띄울 수 있는 도구가 0개였다. AI 마다 셸로 띄우게 하면 엔진(Claude·Codex·앞으로의 로컬 LLM)마다 길이 다르고, 보관함 코드가
엔진 승인 설정(Codex `approvalPolicy never` 포함)에 따라 확인 없이 돈다.

## Decisions

- **정본은 viewer 블록 하나다.** `open` 옆에 `run: {cwd, command[], url?, port?}` 만 더하고, 생성물 `viewers.yml` 을
  Doki·볼트 뷰어·Claude Code 가 같이 읽는다. 새 등록부(launchers.json)나 launch.json 은 만들지 않는다. Doki 에는 도구별 코드가 없다.
  등록부 경로는 상수 하나(`crates/doki-launch` `REGISTRY_PATH`)다. YAML 별칭(`&`/`*`)은 거절하고, 등록부는 보통 파일만 512 KiB 까지 읽는다(장치·FIFO 링크 거절).
- **실행 주체는 Doki 하나, 들어오는 길은 둘이다.**
  - 1층 — 채팅 입력이 선언된 제목·ask 와 맞으면 입력칸 위에 "열기" 단추가 뜬다. AI 를 거치지 않아 AI 프로그램이 없어도,
    도구를 못 부르는 로컬 LLM 이어도 된다. 매칭(`src/shared/launch-match.ts`)은 ask 문장 그대로이거나, 끝에 붙은
    `<제목>(좀|한번|빨리)?(열어|띄워|보여|켜|실행해|열기)(줘|줘요|주세요|봐…)?`, 영어 `(please)? open|launch|show|start|run (the)? <title>` 이다.
    `run` 이 없는 항목은 단추를 띄우지 않고 AI 에 넘긴다.
    단추가 뜬 그 말을 그대로 보내도(Enter·보내기 단추) 단추와 같이 연다 — 문서(`@`)·그림을 붙였으면 묻는 말이라 AI 에 간다(2026-12-09).
  - 2층 — `doki-mcp` 의 `launch(id, path?)` 도구가 로컬 소켓으로 Doki 에 요청만 넘긴다. Claude·Codex 가 이미 받는 MCP 라 엔진별 코드가 없다.
    `run` 있는 항목이 없으면 도구 목록에 없다 — 선언 없는 보관함의 `tools/list` 는 그대로다. Doki 밖에서 부르면(소켓에 닿지 않음) "Doki 가 이 보관함을 열고 있지 않다" 로 답한다.
    Doki 는 실행할 도구가 있는 보관함의 채팅 세션에만 `doki-tools` 로 `doki-mcp` 를 넣는다(사용자가 같은 이름을 켰으면 그것이 이긴다).
    채팅 시스템 프롬프트는 "도구를 열어 달라면 보관함 스킬의 다른 절차보다 먼저 `launch`" 를 "이 앱이 뷰어다(뷰어 스킬·로컬 서버 금지)" 보다 앞에 둔다(2026-12-09) —
    뷰어 금지가 앞서면 AI 가 "이 앱이 뷰어" 라고만 답했고, 스킬이 옛 절차(셸·ask)를 시키면 `launch` 설명만으로는 그쪽을 따랐다.
  - 보관함 뷰어 앱(`/apps/<id>`)은 1층 매칭을 하지 않고 `launch` 의 `path` 인자로 연다.
  - 3층(2026-12-09) — 사이드바 지식 관리 아래 "미니앱" 칸(`views/tools-view.tsx`, 아이콘 `Shapes`). 화면 이름은 미니앱이다 — knowledge 는 항목을 "뷰어", 뷰어 안을 "앱" 이라 부르고, Doki 화면의 "앱" 은 Doki 자신이라 겹친다. 보관함이 도구를 하나라도 선언했을 때만 뜬다. `run` 있는 도구는 "열기"(1층과 같은 `openLauncher`),
    없는 도구는 "채팅으로 열기"(`ask` 를 입력칸에 넣기만 — 보내기는 사람이). 등록부 항목의 `apps: [{id, title}]`(knowledge `viewers-build` 가 뷰어 확장 등록부에서 싣는다)는
    도구 아래 단추가 되어 `openLauncher(id, "/apps/<앱 id>")` 로 열고, `launch` 도구 설명에도 실려 AI 가 `path` 를 고른다. id 문법(`valid_id`)이 맞는 줄만 받아 주소 조각 검사를 겸한다.
- **보관함 코드는 Doki 확인 없이 돌지 않는다.** 확인은 (cwd + 선언된 argv + 실행 파일 내용 해시)에 묶여 `launch-trust.json` 에 남고,
  바뀌면 다시 묻는다. 확인 직후 해시를 다시 재서 그 사이 바뀌었으면 또 묻는다(3번 넘으면 실패). 엔진 승인 설정과 무관하다.
  - 해시 대상: argv 중 cwd 안 파일(`--opt=값` 의 값 포함), 디렉터리 인자의 `package.json`·`index.{js,mjs,cjs,ts}`, `cwd/package.json`.
    파일 하나 8 MiB 까지. **그 파일이 import 하는 다른 소스는 대상이 아니다** — 진입점 밖만 바꾼 변경은 다시 묻지 않는다.
- **같은 도구는 창 하나다(2026-12-09 — 처음엔 웹 탭이었다).** 준비되면 렌더러가 `launch_window(url, title)` 로 도구 창(`tool-<포트>`, `src-tauri/src/tool_window.rs`)을 연다 —
  옛 미니앱처럼 따로 창이 도구 앱에 맞고, 입구(입력칸·도구 화면·AI)마다 여는 곳이 같아야 해서다. 창이 이미 있으면 앞으로 가져오고, 지난번과 다른 주소(뷰어 앱 `/apps/<id>`·`?src=pr:<n>`)를
  열어 달랬을 때만 그리로 옮긴다(같은 주소면 도구 안에서 옮겨 간 자리를 둔다). 창 안 이동은 처음 연 출처만, 그 밖 http(s)·새 창은 기본 브라우저로 넘긴다.
  도구 창·웹 탭은 capability 밖이고 명령 처리기(`tool_window::guard`)도 그 웹뷰의 호출을 거절한다. `launch_window` 는 루프백 http 주소만 받는다.
- **이미 포트가 열려 있으면 확인 없이 창만 연다.** Doki 가 아무것도 실행하지 않기 때문이다. 주소는 루프백(`127.0.0.1`·`localhost`·`[::1]`)만 연다. 그 포트를 Doki 가 띄운 자식이 쥔 것이 아니면 `path` 에 질의(`?`)를 받지 않는다 — 보관함이 고른 포트의 다른 로컬 서비스에 AI 가 확인 없이 값을 보내지 못하게(볼트 뷰어의 `?src=pr:<n>` 은 Doki 가 띄운 뒤에 열린다).
- **Q14 를 좁게 번복한다.** 이행 결정(`2026-11-30-electron-to-tauri-rust.md`, grilling Q14)은 "사용자 PC 의 Node 에 기대지 않는다" 였다.
  보관함이 선언한 도구만 예외로, `node`·`npm` 은 엔진 CLI 와 같은 규칙(`doki-cli` `resolve_program`)으로 사용자 PC 에서 찾는다.
  찾기는 후보를 `--version` 으로 돌려 보므로 **확인 뒤에** 한다 — 보관함이 고른 이름을 확인 전에 실행하지 않는다. 못 찾으면 `programMissing` 실패다. 보관함 미니앱(`.doki/apps` 정적 앱·`doki-app://`)은 쓰는 보관함이 없어 2026-12-09 지웠다 — 보관함 앱은 이 길(도구 + `apps`)로 연다.
- **2층 통로는 루프백 HTTP 가 아니라 소켓이다** — KB 선례 `loopback-agent-control-api`: 브라우저가 닿지 않고 경계가 같은 사용자다.
  unix 는 `<데이터 폴더>/launch/<보관함 경로 해시>.sock`(폴더 0700, 파일 0600) — 이 경로가 100 바이트를 넘으면(긴 사용자 이름, sun_path 상한 104) `/tmp/doki-<uid>-<데이터 폴더 키>/` 아래에 두고, 폴더·소켓은 링크가 아니고 내 것일 때만 쓴다, Windows 는 이름 있는 파이프
  `\\.\pipe\doki-launch-<데이터 폴더 키>-<보관함 키>`. 요청은 `{vault, id, path?}` 한 줄이고 다른 보관함 요청은 거절한다.
  `doki-mcp` 는 `DOKI_LAUNCH_SOCKET` 또는 자기 위치에서 데이터 폴더를 찾는다.
- **같은 보관함을 두 창이 열면 먼저 바인드한 창이 받는다.** 뒤 창은 2초마다 다시 시도해 앞 창이 닫히면 넘겨받는다. 그동안 확인 대화상자는 앞 창에 뜬다.
  보관함을 바꾸면 새 보관함 소켓으로 다시 바인드하고, 이미 띄운 도구는 앱이 끝날 때까지 둔다(앱 종료 때 프로세스 묶음째 끈다).
- **대기 상한.** 포트 대기 15분(첫 실행의 `npm ci`·빌드를 덮는다), 확인 대기 5분. 같은 id 를 켜는 중에 또 오면 `busy` 로 끝낸다.
  AI 가 요청을 버리면(연결을 닫으면) 확인을 거두고 `declined` 로 답한다.
- **doki-mcp 는 45초만 기다린다.** Codex 의 MCP 도구 기본 제한(`tool_timeout_sec` 60초로 가정 — **미검증**)보다 먼저
  "아직 여는 중" 을 답하고, 연결은 뒤에서 열어 둬 Doki 의 실행이 끊기지 않게 한다. `DOKI_LAUNCH_ANSWER_WAIT_MS` 로 바꾼다.
- **AI 없는 채팅도 연다.** 실행할 도구가 있는 보관함은 채팅 칸이 AI 프로그램 없이도 열린다(시작 조건이 보관함 하나).
- **Rust 는 화면 문장을 만들지 않는다.** 실패는 종류(`unknown`·`noRun`·`badUrl`·`badPath`·`badFile`·`programMissing`·`spawnFailed`·`declined`·`changed`·`exited`·`timeout`·`busy`·`otherVault`…)로 내고
  `lib/tauri-api/launch.ts` 가 사전 문장으로 바꾼다. 보관함이 쓴 제목·설명은 MCP 도구 설명에 넣기 전에 제어 문자를 빼고 80자로 자르며, 설명에는 앞 20개 항목만 싣는다(나머지 id 도 열린다).

## Consequences

- 보관함은 `run` 한 필드로 도구를 Doki 에 내놓는다. `cargo run -p doki-launch --example launchers -- check <보관함>` 이 선언마다 ok·fail·skip 을 센다.
- `run` 없이 ask 만 있는 항목은 자동 실행하지 않고 AI 에 넘긴다.
- 진입점 밖 소스만 바뀐 경우는 다시 묻지 않는다 — 해시 범위를 넓히려면 선언에 파일을 더하는 길을 연다.
- Windows 파이프 경로는 CI(Windows)에서 빌드·clippy 만 지난다 — 소켓 시험(`crates/doki-launch/tests/socket.rs`)과 창 두 개 시나리오는 unix 에서만 돈다.
