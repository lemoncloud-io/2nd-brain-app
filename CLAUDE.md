# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Doki(옛 이름 2nd-brain) — 비개발자가 앱 하나로 Claude/Codex/pi/OpenCode CLI 연결 → 개인 볼트(자료 보관함) → 클리핑 → 위키화 →
승인까지 하는 Tauri 2 + Rust 데스크톱 앱 (macOS arm64 · Windows x64). 기능 목록은 `README.md § Features`(한국어 `README.ko.md § 기능`), 사용자·제품 전제는
`PRODUCT.md`, 화면 설계·토큰·화면 문구 규칙은 `DESIGN.md`, 설계 결정 기록은 `docs/decisions/`(Electron → Tauri 이행 기록 =
`docs/decisions/2026-11-30-electron-to-tauri-rust.md`).

## 명령

패키지 매니저는 pnpm, Rust 툴체인은 `rust-toolchain.toml`.

```sh
pnpm install
pnpm dev              # tauri dev — 렌더러 dev 서버(5174, vite.web.config.ts) + src-tauri 창
pnpm lint             # eslint --cache + 화면 한글 스캐너(scripts/ui-hangul.mjs src crates src-tauri/src — 0 이어야 한다)
pnpm typecheck        # tsconfig.node.json(shared·e2e-web specs·설정 파일) + tsconfig.web.json(renderer·shared·e2e-web app)
pnpm test             # vitest — src/**/*.test.ts(x)
pnpm build:web        # 렌더러 웹 빌드 dist-web/ — cargo build -p doki 전에(tauri::generate_context! 가 싣는다)
pnpm build            # typecheck + build:web
pnpm check:entry      # 첫 화면이 받는 JS 상한(scripts/entry-size.mjs — build:web 뒤에)
pnpm test:e2e         # 웹 e2e — 렌더러를 브라우저(Chrome)에서 가짜 백엔드 위에 띄운다(playwright.web.config.ts, e2e-web/)
pnpm test:e2e:stray   # 스위트 뒤 남은 e2e dev 서버 수 — 0 이어야 한다
pnpm gen:bindings     # Rust 명령 → src/shared/ipc/bindings.ts 생성(tauri-specta)
pnpm check:bindings   # 생성물이 최신인지 — 명령·타입을 바꾼 PR 은 gen:bindings 결과를 같이 커밋한다
node scripts/fetch-git.mjs   # 번들 git 받기(src-tauri/resources/git, 커밋하지 않는다) — Rust 테스트 전에
cargo test --workspace       # 크레이트·src-tauri 테스트
cargo run --release -p doki-wiki --example search_bench   # 검색·문서 목록 측정(합성 보관함 1,000·3,000문서)
cargo run --release -p doki-vault --example watch_start_bench   # 보관함 감시 시작 측정(합성 보관함 1,000·10,000·50,000파일, 기록 docs/perf/vault-watch-start.md)
cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all --check
pnpm exec tauri build        # 설치본 — 릴리스 절차는 docs/RELEASE.md
```

PR 검사는 `.github/workflows/ci.yml`(macOS 두 러너가 나란히: lint·typecheck·test·build:web·check:entry / 웹 e2e)과 `rust.yml`(macOS·Windows: fmt·clippy·cargo test —
PR 은 Rust 쪽 경로가 바뀔 때만). main push 에서는 둘 다 다시 돌지 않는다. 같은 명령을 로컬에서 돌리면 CI 와 같다. **머지 조건** — `ci` 의 `macos` 관문 잡이 초록이어야
main 에 머지된다(브랜치 보호 — 검사·e2e 둘 다 성공해야 초록). Rust 를 고친 PR 은 `rust` 도 초록인지 보고 머지한다.

단일 테스트:

```sh
pnpm vitest run src/renderer/src/lib/tauri-api/vault.dom.test.ts
pnpm vitest run -t '<테스트 이름>'
pnpm exec playwright test -c playwright.web.config.ts e2e-web/specs/chat.spec.ts   # 웹 e2e 한 파일
cargo test -p doki-wiki --test search_parity
cargo test -p doki --test ipc_wikify        # src-tauri 통합 테스트(가짜 CLI 로 명령을 끝까지)
```

- DOM 이 필요한 vitest 파일은 `*.dom.test.ts(x)` + 첫 줄 `// @vitest-environment jsdom`.
- **대조 픽스처는 동결이다** — `crates/*/tests/fixtures/{search-parity,graph-lint-parity,ingest-parity,clip-parity}.json`·
  `contract-cases.json`·`test/fixtures/corpus/` 는 Electron 판(TS)이 쓴 기대값이고, 그것을 만들던 TS 테스트·스크립트
  (`DOKI_PARITY_WRITE=1`·`export-clip-corpus`)는 Electron 판과 함께 지웠다. Rust 테스트가 그 값을 읽어 계속 대조하니
  Rust 동작을 일부러 바꿀 때만 JSON 을 손으로 고친다(재생성 원본 없음).
  `crates/doki-verify/tests/vault_kit_parity.rs` 는 다르다 — 개발 PC 의 `python3` 로 vault-kit 원본 `vault_verify.py` 를 같이 돌려 판정을 대조한다.
- 코드 스타일: TS 는 prettier(작은따옴표, 세미콜론 없음, 폭 100, trailing comma 없음)와 함수 반환 타입 명시(eslint), Rust 는 `cargo fmt`·clippy `-D warnings`.

## Claude Code 하네스

팀이 같이 쓰는 설정은 `.claude/settings.json`(자주 쓰는 검사 명령 허용, 생성물 `src/shared/ipc/bindings.ts` 편집 금지, 대조 픽스처 편집은 묻기)과
`.claude/skills/` 다. 개인 설정은 `.claude/settings.local.json`(커밋하지 않는다).

| 스킬                | 언제                                    |
| ------------------- | --------------------------------------- |
| `/doki-setup`       | 개발 PC 처음 준비·점검                  |
| `/doki-check`       | 바뀐 경로에 맞춰 CI 와 같은 검사        |
| `/doki-ipc`         | Rust 명령(IPC) 추가·변경                |
| `/doki-text`        | 화면 문구·사전(ko·en)                   |
| `/doki-e2e`         | 웹 e2e spec 쓰기·실패 가리기            |
| `/doki-review`      | 새 컨텍스트에서 변경 리뷰(고치지 않음)  |
| `/doki-investigate` | 빨간 신호의 근본 원인 찾기              |
| `/doki-pr`          | 자기 점검 → 커밋 → PR(사람이 부를 때만) |

스킬은 순서와 빠뜨리기 쉬운 곳만 적고 규칙은 이 파일·`DESIGN.md` 를 가리킨다 — 규칙을 바꾸면 이 파일을 고치고, 스킬은 절차가 바뀔 때만 고친다.
같은 이름의 개인 스킬(`~/.claude/skills/`)이 있으면 그쪽이 이긴다 — 그래서 `doki-` 를 붙였다.

## 외부 입력

- **vault-kit** — 볼트 뼈대·`vault-ingest-agent.md`·검증 스크립트는 `resources/vault-kit` 에 커밋돼 있다.
  처음엔 `lemoncloud-io/2nd-brain` 에서 뽑아 왔지만 이제 이 레포가 정본이다 — 에이전트 계약은 여기서 고친다.
  설치본에는 `src-tauri/tauri.conf.json` `bundle.resources` 가 뼈대(`vault-skeleton`)만 싣는다.
- 앱은 사용자 PC 의 git·Python 을 쓰지 않는다 — git 은 번들(`scripts/fetch-git.mjs` 가 받는 dugite-native, 실행은 `crates/doki-git`),
  병합 전 검증은 `crates/doki-verify`(Rust).

## 아키텍처

세 층이다: **렌더러**(`src/renderer`, React 19 + Tailwind 4 + zustand, vite 가 `dist-web/` 로 묶는다) ↔ **어댑터**
(`src/renderer/src/lib/tauri-api/`) ↔ **Rust**(`src-tauri` = Tauri 셸·명령, `crates/*` = 도메인). `src/shared` 는 렌더러·시험이
import 하는 순수 TS 다(Node·DOM API 를 쓰지 않는다).

**IPC** — 렌더러 화면은 `window.api`(`AppApi`) 만 부른다. 정본은 두 곳이다.

- `src/shared/ipc-contract.ts`·`src/shared/ipc/*.ts` — 화면이 보는 타입(`AppApi`·이벤트·결과). 어댑터가 `satisfies` 로 맞춘다.
- `src-tauri/src/commands/*.rs` — Rust 명령(`<도메인>_<동사>`). tauri-specta 가 `src/shared/ipc/bindings.ts` 를 생성한다(손으로 고치지 않는다).
  새 IPC 는 ① Rust 명령 + `pnpm gen:bindings` ② `lib/tauri-api/<도메인>.ts` 어댑터 ③ `AppApi` 타입 ④ `lib/tauri-api/app-api-names.ts`
  이름 목록(`Record<keyof AppApi, true>` — 빠지면 typecheck 가 막는다). 목록은 `ported.test.ts` 가 `PORTED`(index.ts)와 대조하고, 안 옮긴 것은
  Chromium 전용 `getProcessMetrics`·`startTrace`·`stopTrace` 셋뿐이다.
  `AppApi` 를 바인딩에서 파생하지 않는다 — 어댑터는 Rust 가 준 실패 종류(kind)를 화면 문장(사전)으로 바꾸는 층이라 두 타입이 같지 않다.
  Rust → 렌더러 푸시 이름은 `src-tauri/src/lib.rs` `events` 와 `lib/tauri-api/events.ts` 가 같은 문자열이다.
  렌더러에서 `@tauri-apps/*`·바인딩은 `lib/tauri-api/` 안에서만 import 한다(eslint `no-restricted-imports`). `main.tsx` 가 `install.ts` 로
  `window.api` 를 먼저 채운다. 부팅 값(테마·언어·볼트 URL 꼴)은 Rust 가 창을 만들 때 `window.__DOKI_BOOT__` 로 심는다.

**크레이트** — `crates/` 는 창·대화상자를 모르는 도메인 라이브러리이고 `src-tauri` 가 상태·설정에 묶어 명령으로 내놓는다.
`doki-git`(번들 git 실행) · `doki-vault`(보관함 만들기·열기·트리·문서·기록·감시·`vault://`) · `doki-wiki`(파싱·링크·태그·BM25 검색·그래프·린트) ·
`doki-engine`(CLI 자식 프로세스 + `EngineEvent` 스트림) · `doki-cli`(네 엔진 찾기·로그인·설치·사용량·모델 목록·ollama 감지) · `doki-chat`(채팅 세션 풀·대화 저장) ·
`doki-ingest`(위키화) · `doki-review`(승인·병합·되돌리기) · `doki-verify`(병합 전 검증) · `doki-lint`(AI 점검·페이지 합치기) ·
`doki-clip`(문서→글 변환) · `doki-note`(채팅 노트 쓰기·되돌리기) · `doki-github`(로그인·PR·팀 동기화·팀 저장소) · `doki-settings`(settings.json) ·
`doki-diagnostics`(기록·진단 묶음) · `doki-web`(웹 탭 자식 webview 정책) · `doki-launch`(보관함 선언 도구 — 등록부·확인 해시·실행·요청 소켓) · `doki-mcp`(보관함 MCP 서버 바이너리).
`src-tauri/src` 의 `state.rs`(앱 상태)·`window.rs`·`update.rs`·`nav.rs`·`launch.rs`·`team.rs` 등은 셸 쪽 일이다.

**엔진** — `doki-engine` 의 한 번 돌고 끝나는 실행(위키화·AI 점검·위키 초안·선택 영역 고치기)은 웹 도구 없이 보관함 안에서만 돈다.
**채팅**은 대화마다 AI 프로그램을 켜 두고 질문을 다음 턴으로 보낸다(`docs/decisions/2026-10-23-chat-keeps-session-open.md`, 구현 `crates/doki-chat`):
Claude 는 stream-json 세션, Codex 는 `codex app-server` JSON-RPC thread 하나, pi 는 `--mode rpc`(승인은 Doki 확장의 confirm), opencode 는 `opencode serve`(127.0.0.1·대화마다 비밀번호, HTTP+SSE).
pi·opencode 는 사용자 설정 파일을 쓰지 않는다 — MCP·로컬 모델(ollama)은 실행마다 덧씌운다(`docs/decisions/2026-12-08-pi-opencode-engines.md`). 승인은 `permission` 이벤트 → `respond`, 읽기 전용 턴은 쓰기 도구를 거절한다.
MCP 서버(`doki-mcp`)와 웹 도구는 채팅 세션과 선택 영역 고치기(MCP 만)에만 넘긴다.
보관함이 `viewers.yml` 에 실행 방법(`run`)을 선언한 도구는 Doki 만 켠다 — 입력칸 "열기" 단추, 사이드바 "미니앱" 화면(`views/tools-view.tsx`, 선언한 보관함에만 — 도구 안 앱 `apps` 는 `/apps/<id>` 로 연다), `doki-mcp` `launch` 도구(로컬 소켓)가 같은 확인 → 실행 → 도구 창(`src-tauri/src/tool_window.rs`, 도구마다 창 하나)을 지난다(`src-tauri/src/launcher.rs`, 결정 = `docs/decisions/2026-12-08-chat-launches-vault-tools.md`).

**볼트 = git 저장소** — 볼트의 모든 변경은 커밋이다.

- 위키화: 에이전트가 `app/ingest-YYYY-MM-DD(-n)` 작업 브랜치를 만들고 커밋까지만 한다. 앱이 실행 전 상태를
  고정하고 실행 후 계약을 확인한다(`crates/doki-ingest`). 승인 화면이 페이지별 확정·원복 후
  기본 브랜치(main/master)에 병합한다(`crates/doki-review`).
- 사람이 앱에서 고친 것은 `edit: …`, 채팅 답의 부분 되돌리기는 `undo: …` 커밋.
- 팀 동기화(`crates/doki-github`·`src-tauri/src/team.rs`): 주기적으로 원격을 보기만 하고 알림, 한 번 눌러 받기.
  내 수정 공유는 `app/edits-<시각>` 브랜치 push + GitHub PR — device flow 로그인(토큰은 OS 키체인), REST.
  네트워크 git 은 github.com 으로 갈 때만 토큰을 환경 변수 헤더로 싣고, 로그인 전이면 띄우지 않고 `login` 실패로 끝낸다.
  앱 커밋 작성자는 한 곳(`doki-git`).
- 파일 감시와 볼트 파일을 렌더러에 주는 `vault://` 프로토콜은 `crates/doki-vault`.

**검색** — 키워드 BM25(한글 부분 일치). 정본은 Rust `doki-wiki`. 렌더러가 문서를 바로 해석할 때는 `src/shared/wiki/`(순수 함수 — 파싱·검색·린트·그래프)를 쓴다.

**렌더러** — 셸은 왼쪽 사이드바 · 가운데 문서 자리(탭·좌우 분할) · 오른쪽 채팅 칸. 탭·기록·화면 상태는
`renderer/src/store/`(zustand), 화면은 `views/`, 순수 로직은 `lib/`(대부분 테스트 동반). 편집기는 CodeMirror 6
라이브 미리보기(`lib/live-preview.ts`). 첫 화면에 안 쓰는 화면·큰 라이브러리는 `components/lazy-part.tsx` 의 `lazyPart` 로 처음 쓸 때 받고
(받는 중·못 받음 화면이 딸려 있다), 중앙 화면은 처음 볼 때 마운트한다. 첫 묶음이 상한을 넘으면 CI 의 `pnpm check:entry` 가 막는다. 웹 탭은 문서 자리 위에 겹친 Tauri 자식 webview(`doki-web`)다.

**패키지 자리** — 렌더러·시험만 쓰므로 npm 패키지는 모두 `devDependencies` 다(vite 가 `dist-web/` 로 묶는다). `dependencies` 는 없다.
`pnpm.onlyBuiltDependencies` 는 `esbuild` 하나.
`pnpm.overrides` 는 부모 범위 밖의 보안 수정 둘이다 — katex(HTML 을 만드는 `rehype-katex`·`mermaid` 와 CSS 의 판이 같아야 한다. 올릴 때 `package.json` 의
`katex` 와 같이 바꾼다, `chat-markdown.test.tsx` 가 본다)와 typescript-estree 의 minimatch. 부모가 새 판을 받으면 지운다.

## 테스트 인프라

- 엔진 CLI 는 가짜로 돈다: `test/fixtures/fake-claude/<시나리오>/claude`·`fake-codex/…` 를 경로로 직접 부른다(unix 전용 —
  `#![cfg(unix)]`) — `crates/doki-engine`·`crates/doki-cli`·`src-tauri/tests/ipc_engine_*.rs`·`ipc_chat_*.rs`. 설치 스크립트는
  `DOKI_INSTALL_CMD_<ENGINE>` env 로 갈아 끼운다(`test/fixtures/fake-installer`). 보관함 뼈대는 `test/fixtures/vault-template`.
  Windows 의 `.cmd` 띄우기만 `fake-claude/session/claude.cmd`(같은 가짜를 감싼 것)로 본다 — `crates/doki-chat/tests/claude_cmd_windows.rs`(`#![cfg(windows)]`).
- `src-tauri/tests/ipc_*.rs` 는 명령을 가짜 CLI·번들 git 으로 끝까지 돈다(먼저 `pnpm build:web`·`node scripts/fetch-git.mjs`).
  `ipc_launch.rs` 는 `cargo build -p doki-mcp` 도 먼저 — 가짜 서버 `test/fixtures/launch-server/server`·MCP 호출기 `test/fixtures/mcp-call` 는 확장자 없는 node 스크립트다(eslint 밖).
  `brand.rs` 는 옛 이름 잔존, `bindings_fresh.rs` 는 생성물 최신 여부, `release_config.rs` 는 릴리스 설정, `capabilities.rs` 는 웹뷰 권한, `uninstall.rs` 는 언인스톨러(`build/`)와 삭제 경로 정본의 대조를 본다.
- 웹 e2e(`e2e-web/`): `app/` 이 가짜 백엔드(`fake-backend.ts`, tauri `mockIPC`)를 먼저 깔고 렌더러를 띄우고, `specs/*.spec.ts` 가
  Playwright 로 화면을 훑는다. 화면 이동은 `e2e-web/specs/helpers.ts` 의 함수로만 한다 — 셸 구조가 바뀌면 거기만 고친다.
  dev 서버는 5176(`e2e-web/vite.config.ts`), 설치된 Google Chrome 을 쓴다. 부하 높은 머신에서는 무관한 spec 이 흔들린다 — 실패 spec 은 단독 재실행으로 가린다.
  `?demo=en|ko` 는 README 스크린샷용 예시 보관함(`app/demo-vault.ts`)을 연다 — `scripts/capture-readme-shots.mjs` 가 찍어 `docs/media` 에 둔다(성장 재생 WebP 는 ffmpeg·img2webp 필요).
- 렌더러 어댑터 시험은 `mockIPC`(`@tauri-apps/api/mocks`) 위에서 `*.dom.test.ts` 로 돈다.

## 화면 문구

사용자는 CLI·git·frontmatter 를 모른다. 저장 구조 이름(vault, merge, `raw/`, orphan…)을 화면에 내지 않고
`DESIGN.md § 화면 말` 의 표를 따른다. 원문(경로·엔진 오류)은 툴팁·"자세히" 에 남긴다. 실패 메시지는
무엇이 안 됐는지(`lib/user-error.ts`) + 다음 할 일 하나 + 접어 둔 원문. 몇 분 걸리는 일은 경과 시간·진행 수를 같이 보인다.
**Rust 는 화면 문장을 만들지 않는다** — 실패를 종류(kind·code)로 내고 `lib/tauri-api/*.ts` 어댑터가 사전 문장으로 바꾼다.
화면 언어는 한국어(기본)·영어다(`docs/decisions/2026-10-23-i18n-typed-dictionary.md`). 새 문구는 컴포넌트·어댑터에
한글로 쓰지 않고 사전에 둔다 — `src/shared/i18n/ko/<영역>.ts` 가 정본, `en/<영역>.ts` 는 `typeof ko` 라 키·인자가 어긋나면
typecheck 가 막는다. 읽는 곳: 컴포넌트 `useT()`, 콜백·이펙트·어댑터 `getT()`(renderer `lib/i18n`), shared `currentT()`.
모듈 최상단 상수에 `getT()` 결과를 담지 않는다 — 언어를 바꿔도 남는다. 앱은 ko 사전만 처음부터 싣고 en 은 쓸 때 받는다(`lib/i18n` `showLanguage`).
vitest 는 `src/shared/i18n/test-setup.ts` 가 둘 다 싣는다.
조사는 ko 함수 안에서 `josa()`, 영어 복수는 en 함수 안에서. 용어 대응은 `DESIGN.md § 영어 화면`. 볼트에 남는 글(씨앗·run-log·
커밋·PR 본문·충돌 파일 이름)과 AI 프롬프트는 한국어 그대로 두고 `ui-hangul-ignore: <사유>` 를 단다 — `pnpm lint` 가 스캐너로
나머지 한글 리터럴 0을 확인한다. 스캐너는 TS(`src`)와 Rust(`crates`·`src-tauri/src` 의 `*.rs`)를 모두 본다. Rust 는 파일 머리
`//! ui-hangul-ignore: <사유>` 로 그 파일을, `// ui-hangul-ignore: <사유>` 로 바로 다음 문장을 건너뛴다(주석·테스트 코드는 세지 않는다).
새 영역은 ko·en 파일을 만들고 두 `index.ts` 에 등록한다.

## 문서 동기화

기능을 바꾸면 `README.md § Features` 와 `README.ko.md § 기능` 서술도 같은 커밋에서 고친다. 커밋은 Conventional Commits
(`feat(scope): …`, 영어 subject).
