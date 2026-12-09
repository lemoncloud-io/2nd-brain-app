<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" width="104" alt="Doki 앱 아이콘">
</p>

<h1 align="center">Doki</h1>

<p align="center">
  <b>읽은 것을 위키로. 페이지는 AI가 쓰고, 남길지는 내가 정합니다.</b><br>
  macOS·Windows 용 오픈소스 세컨드 브레인 앱입니다. 터미널도 git 도 몰라도 되고, 가입할 서버도 없어요.
</p>

<p align="center">
  <a href="https://github.com/lemoncloud-io/doki-app/releases/latest"><img alt="최신 릴리스" src="https://img.shields.io/github/v/release/lemoncloud-io/doki-app?label=%EB%B0%9B%EA%B8%B0&color=FF6B4A&labelColor=20242C"></a>
  <img alt="macOS arm64 · Windows x64" src="https://img.shields.io/badge/macOS_arm64_·_Windows_x64-2BA5A0?labelColor=20242C">
  <img alt="Claude Code · Codex" src="https://img.shields.io/badge/AI-Claude_Code_·_Codex-FFC43D?labelColor=20242C">
  <a href="LICENSE"><img alt="Apache 2.0" src="https://img.shields.io/badge/license-Apache--2.0-20242C?labelColor=20242C"></a>
</p>

<p align="center">
  <a href="README.md">English</a> · <b>한국어</b>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/ko-doc-dark.png">
    <img src="docs/media/ko-doc-light.png" alt="왼쪽 파일 트리, 가운데 위키 페이지, 오른쪽에 참고한 페이지를 밝힌 채팅 답이 있는 세컨드 브레인 앱 Doki 화면" width="900">
  </picture>
</p>

**Doki 는 오픈소스 AI 세컨드 브레인(제2의 뇌) 앱입니다.** 모아 둔 기사·PDF·메모를 이미 쓰고 있는 AI(Claude Code·Codex)에
넘겨 서로 링크로 이어진 마크다운 위키 페이지를 쓰게 하고, 위키에 넣기 전에 한 장씩 읽어 보게 합니다. 나중에 채팅으로 물으면
내 위키를 근거로 답하고 참고한 페이지도 알려 줍니다.

모아 둔 자료는 대개 다시 펼쳐 보지 않습니다. Doki 는 옵시디언·터미널·git 을 배우지 않고 나만의 지식 베이스를 만들고 싶은
사람을 위한 앱이에요.

## 이렇게 돌아갑니다

| 1. 모으기 | 2. 초안 | 3. 승인 | 4. 묻기 |
| :-- | :-- | :-- | :-- |
| 글·링크·PDF·워드·엑셀·파워포인트·한글(hwp) 파일을 끌어다 놓으면 글로 바꿔 보관합니다. | AI가 자료로 서로 이어진 위키 페이지를 씁니다. 작업은 따로 떼어 둔 브랜치에서 해서 위키는 그대로예요. | 초안을 한 장씩 읽고 포함하거나 뺍니다. 포함한 페이지만 위키에 들어가요. | 채팅이 내 위키를 근거로 답하고 참고한 페이지를 보여 줍니다. |

## 왜 Doki 인가요

- **준비할 게 없어요.** Claude Code·Codex CLI 설치와 로그인을 앱이 대신합니다.
- **내 계정으로, 우리 서버 없이.** 내 AI 구독과 GitHub 계정으로 돕니다. 이 프로젝트는 서버·구독·결제를 두지 않아요.
- **내 컴퓨터의 평범한 파일.** 보관함은 git 으로 관리하는 마크다운 폴더입니다. 모든 변경이 커밋이라 무엇이든 되돌릴 수 있어요.
- **넣을지는 내가 정해요.** AI가 위키 페이지 초안을 쓰면, 위키에 넣을 페이지는 사람이 고릅니다. 채팅으로 부탁한 노트·계획은 바로 쓰이고 하나씩 되돌릴 수 있어요.
- **팀으로도 써요.** GitHub 로그인 하나로 보관함을 나누고, 팀의 변경을 받고, 내 수정은 확인 요청(PR)으로 보냅니다.
- **한국어 · English.** 화면 언어는 설정에서 바꿉니다.

## 둘러보기

### 승인

<p align="center">
  <img src="docs/media/ko-review.png" alt="초안 페이지 세 개가 읽기·포함·빼기 단추와 함께 놓인 승인 탭" width="900">
</p>

새 초안은 승인 탭에서 기다립니다. 목록 옆에 페이지를 열어 읽고 포함하거나 빼세요. 기다리는 동안 직접 고친 페이지에는 표시가
붙고 빼기 단추가 잠겨, 고친 내용을 실수로 잃지 않습니다.

### 검색과 그래프

<p align="center">
  <img src="docs/media/ko-search.png" alt="'기억'으로 찾은 검색 결과와 강조된 낱말" width="49%">
  <img src="docs/media/ko-graph.png" alt="링크로 이어진 위키 페이지를 묶음별로 그린 3D 그래프" width="49%">
</p>

검색은 문서를 내용으로, PDF·그림 같은 파일을 이름으로 찾습니다. 3D 그래프에서는 링크가 많은 페이지일수록 크고 밝게 보이고,
점을 누르면 그 페이지가 옆에 열립니다.

### 성장 재생

<p align="center">
  <img src="docs/media/ko-graph-growth.webp" alt="성장 재생: 위키 그래프가 실제 링크를 따라 첫 페이지에서 전체로 자란다" width="760">
</p>

성장 재생은 첫 페이지부터 지금까지, 위키에 실제로 있는 링크를 따라 그래프를 다시 그립니다.

<sub>화면은 학습·기억에 관한 공개 지식으로 만든 예시 보관함입니다. 실제 사용자 자료는 없습니다.</sub>

## 기능

**시작과 보관함**

- 첫 실행 다섯 단계: 무엇을 정리할지, AI 연결, GitHub 로그인(건너뛸 수 있음), 보관함 만들기, GitHub에 올리기. 로그인했다면 보관함 원본으로 내 비공개 저장소(`doki`)를 만들어 줍니다.
- 쓰던 마크다운 폴더를 그대로 열거나, 있던 파일을 건드리지 않고 보관함으로 바꿉니다.
- 처음 만든 보관함에는 `areas/`(일일 노트·주간 보고·아이디어)와 그 양식이 들어 있습니다. 개인 노트 자리 `private/` 는 git 이 무시해 커밋·공유되지 않아요.
- 도움말 메뉴에 사용 안내, 일곱 장짜리 소개 투어, 단축키 표, 문제 알리기가 있습니다.

**자료와 초안**

- 글·URL·PDF·한글(hwp·hwpx)·워드·엑셀·파워포인트를 넣습니다. 웹 탭에서 보던 페이지도 바로 담아요.
- AI가 초안을 쓰는 동안 자료마다 어디까지 왔는지 보고, 쓰는 글을 그대로 따라 읽을 수 있습니다.
- 점검은 구조 검사와 AI 점검(모순·오래된 내용·빠진 페이지·같은 내용)을 하고, 같은 내용의 두 페이지를 합칩니다.

**읽고 쓰기**

- 라이브 미리보기 마크다운 편집기: `[[` 자동완성, 템플릿, 그림 붙여넣기, 고른 글을 AI로 고치기.
- 링크에 마우스를 올리면 미리보기. 여기를 가리키는 페이지, 끊긴 링크, 링크 없이 이름만 적은 곳을 모아 보여 줍니다.
- 탭, 좌우 분할, 웹 탭, 태그, 사이드바와 채팅을 숨기는 '문서만' 보기.
- 그림·PDF·소리·영상·워드·파워포인트 미리보기. Bases(`.base`) 파일은 표·카드·목록·칸반으로 봅니다.
- 문서마다 기록이 남아 버전을 비교하고 원하는 때로 되돌립니다.

**찾기와 그래프**

- 한글 부분 일치 키워드 검색(BM25). 태그·파일 종류로 거릅니다.
- 묶음과 성장 재생이 있는 3D 링크 그래프.

**채팅**

- 오른쪽에 늘 열려 있습니다(⌘J). 대화마다 AI 세션을 켜 두어 앞에서 한 말을 기억해요.
- `@` 로 문서 붙이기, 그림 붙여넣기, GitHub PR·이슈·웹 주소 읽기, `/` 빠른 명령, MCP 서버 연결.
- 답이 파일을 쓰면 카드에서 바뀐 곳을 하나씩 보고 되돌릴 수 있습니다. 허용 범위 밖 도구는 먼저 물어봐요.
- 문서에서 글을 고르면 그대로 채팅에 인용해 물을 수 있습니다.
- 모델과 생각 깊이를 고르고, 대화가 얼마나 찼는지·요금제를 얼마나 썼는지 봅니다.
- 보관함이 선언한 도구(볼트 뷰어 등)를 채팅이나 사이드바 **미니앱**(미니앱이 있는 보관함에만 보여요)에서 엽니다. 도구 안의 앱도 단추로 바로 열어요. 처음 한 번 실행할 명령을 보여 주고 물은 뒤 도구마다 따로 창으로 열어요.

**팀**

- GitHub 로그인 하나로 팀 보관함을 만들고, 초대하고, 들어갑니다.
- 팀이 변경을 올리면 알려 주고, 한 번에 받습니다.
- 내 수정과 승인한 위키는 GitHub 으로 갑니다. 혼자 쓰는 저장소에는 바로 올리고, 팀 저장소에는 확인 요청(PR)을 엽니다. 공개 저장소에는 올리지 않아요.

**그 밖**

- 다른 AI 앱에서 이 보관함 쓰기: Claude Code·Claude 앱·Codex 에 읽기 전용 MCP 서버(검색·읽기·백링크·목록)를 보관함마다 연결합니다.
- 라이트·다크 테마, 앱 업데이트, 내보내기 전까지 이 컴퓨터에만 남는 진단 기록.
- 개발 빌드에서는 pi·OpenCode(이 컴퓨터의 ollama 모델 포함)도 쓸 수 있습니다.

## 시작하기

1. [Releases](https://github.com/lemoncloud-io/doki-app/releases/latest) 에서 최신 `.dmg`(mac) 또는 `setup.exe`(Windows)를 받습니다.
2. Doki 를 엽니다. 첫 실행이 무엇을 정리할지, 어떤 AI를 쓸지, 보관함을 어디에 둘지를 한 번에 하나씩 묻습니다.
3. 자료 몇 개를 넣고 초안을 만든 뒤, 남길 페이지를 승인합니다.

GitHub 로그인은 나중에 해도 됩니다. 자세한 설치·삭제는 [아래](#설치와-삭제)를 보세요.

## 자주 묻는 질문

### Doki 는 무엇인가요?

macOS·Windows 용 무료 오픈소스 세컨드 브레인(제2의 뇌) 앱입니다. 자료를 모으면 AI(Claude Code·Codex)가 서로 링크로
이어진 위키 페이지 초안을 쓰고, 남길 페이지는 내가 승인합니다. 채팅은 그 위키를 근거로 답해요.

### 세컨드 브레인이 뭔가요? Doki 는 어떻게 만들어 주나요?

세컨드 브레인은 읽고 배운 것을 다시 찾아 쓸 수 있게 머리 밖에 쌓아 둔 개인 지식 베이스입니다. 대부분의 세컨드 브레인·PKM(개인
지식 관리) 도구는 노트를 쓰고 잇는 일을 사람이 다 합니다. Doki 에서는 AI가 페이지를 쓰고 이어 주고, 무엇을 남길지만 내가 정해요.

### 옵시디언(Obsidian)과 무엇이 다른가요?

옵시디언은 페이지를 직접 쓰고 잇는 마크다운 편집기이고, AI는 따로 설정한 플러그인으로 붙입니다. Doki 는 AI를 중심에 둔
앱입니다. Claude Code·Codex 설치를 대신하고, 페이지 초안을 쓰고, 승인을 받습니다. 읽고 쓰고 찾는 것, Bases 표·카드 보기까지
Doki 하나로 됩니다. 보관함은 평범한 마크다운 폴더라 다른 마크다운 편집기로도 열 수 있어요.

### NotebookLM 이나 ChatGPT 파일 올리기와는 무엇이 다른가요?

그런 도구는 그 서비스에 올린 파일을 근거로 답합니다. Doki 는 AI가 배운 것을 내 컴퓨터의 위키 페이지로 써서 git 에 남깁니다.
모든 페이지를 읽고 고치고 찾고 되돌릴 수 있고, Doki 없이도 그대로 쓸 수 있어요.

### 어떤 AI를 쓰나요?

내 것을 씁니다. Claude Code CLI(내 Claude 계정)나 Codex CLI(내 ChatGPT 계정)로 돌고, 첫 실행에서 설치까지 앱이
대신합니다. 모델과 추론 강도는 채팅에서 고릅니다.

### 무료인가요?

네. Doki 는 Apache 2.0 라이선스 오픈소스입니다. AI는 내가 쓰는 Claude·Codex 계정으로 돌고, 이 프로젝트는 돈을 받지 않습니다.

### 내 자료는 어디에 저장되나요?

내 컴퓨터에 있습니다. 보관함은 폴더(git 저장소)이고, 이 프로젝트에는 서버가 없어요. 밖으로 나가는 것은 둘뿐입니다. AI
프로그램에 보내는 질문·문서, 그리고 GitHub 에 올리기로 고른 보관함. 공개 저장소에는 올리지 않습니다.

### AI가 페이지를 잘못 쓰면요?

빼면 됩니다. 초안은 따로 떼어 둔 브랜치에서 쓰이고, 포함한 페이지만 위키에 들어갑니다. 넣은 직후에는 통째로 되돌릴 수 있고,
모든 변경이 커밋이라 문서 기록에서 예전 버전으로 돌아갈 수도 있어요.

### 쓰던 노트를 그대로 쓸 수 있나요?

네. 이미 있는 마크다운 폴더를 열거나 보관함으로 바꿀 수 있습니다. 원래 파일은 바꾸지 않아요.

### 팀이 위키 하나를 같이 쓸 수 있나요?

네. GitHub 로그인 하나로 보관함을 나누고, 팀의 변경을 받고, 내 수정은 확인 요청(PR)으로 보냅니다.

### 어떤 컴퓨터에서 되나요?

Apple Silicon mac(arm64)과 Windows x64 입니다. Intel mac·Linux 설치본은 없습니다.


## 설치와 삭제

**mac.** `.dmg` 를 열어 Doki 를 `Applications` 로 끌어 놓으세요. 지울 때는 터미널에서
`bash "/Applications/Doki.app/Contents/Resources/Uninstall Doki.command"` 를 실행하세요. 앱과 앱 데이터, Doki 가 설치한
CLI 를 지웁니다. 앱을 휴지통으로 옮기면 앱만 지워집니다.

**Windows.** `setup.exe` 를 실행하세요. 관리자 권한은 필요 없습니다. 아직 코드 서명이 없어서 SmartScreen 경고가 뜨면
**추가 정보**, **실행**을 차례로 누르세요. 지울 때는 **설정 → 앱 → 설치된 앱**에서 지우세요.
Doki 가 설치한 CLI 가 있으면 같이 지울지 한 번 묻습니다. **앱 데이터 지우기**를 고르면 Doki 설정까지 지웁니다.

Claude·Codex CLI 는 설치본에 들어 있지 않고, 첫 화면의 **설치** 단추로 받습니다. Doki 를 지워도 보관함 폴더와 직접 설치한
CLI 는 그대로 남습니다. 자세한 내용은 [`docs/RELEASE.md`](docs/RELEASE.md) § 언인스톨과 [`docs/INSTALL-TEST.md`](docs/INSTALL-TEST.md) 에 있습니다.

## 개발

Tauri 2 + Rust 앱이고 화면은 React 19 입니다. Node 22, pnpm 10, `rust-toolchain.toml` 의 Rust 툴체인이 필요합니다.

```sh
pnpm install
pnpm dev                # 개발 창 (tauri dev)
pnpm lint
pnpm typecheck
pnpm test               # vitest (렌더러·shared)
pnpm test:e2e           # 렌더러를 가짜 백엔드 위에 띄운 웹 e2e (Playwright, Chrome)
cargo test --workspace  # Rust 크레이트·src-tauri
pnpm exec tauri build   # 설치본 (릴리스 절차는 docs/RELEASE.md)
```

- `src/renderer` 는 React 화면, `src-tauri` 는 Tauri 셸과 명령, `crates/*` 는 도메인(git·보관함·위키·검색·엔진·채팅·초안·승인·GitHub)입니다. 전체 지도는 [CLAUDE.md](CLAUDE.md).
- main 으로 가는 PR 마다 `ci.yml`(lint·typecheck·vitest·빌드와 웹 e2e 를 나란히)을, Rust 를 건드린 PR 에는 `rust.yml`(macOS·Windows cargo test)도 돌립니다. `ci` 의 `macos` 관문이 초록이어야 머지됩니다.
- 앱은 사용자 PC 의 git·Python 을 쓰지 않습니다. git 은 번들하고(`node scripts/fetch-git.mjs`), 병합 전 검증은 Rust(`crates/doki-verify`)가 합니다.
- 이 README 의 그림은 `scripts/capture-readme-shots.mjs` 가 웹 e2e 앱의 예시 보관함(`?demo=en|ko`)을 띄워 찍습니다.

PR 전에 [CONTRIBUTING.md](CONTRIBUTING.md) 를 읽어 주세요. 취약점 제보는 [SECURITY.md](SECURITY.md), 사용자·제품 전제는
[PRODUCT.md](PRODUCT.md), 화면 설계는 [DESIGN.md](DESIGN.md), 설계 결정 기록은 [`docs/decisions/`](docs/decisions) 에 있습니다.

## 라이선스

[Apache 2.0](LICENSE)
