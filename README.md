<img src="docs/media/hero-ko.svg" width="1200" alt="2nd-brain — AI가 쓰고, 사람이 승인하는 개인 위키. 자료를 넣으면 AI가 위키 초안을 쓰고, 사람이 승인한 페이지가 링크로 이어져 그래프로 자라고, 채팅이 그 위키를 근거로 답한다.">

<p align="center">
  <b>자료를 모으면 AI가 위키로 정리하고, 사람은 페이지마다 확인만 합니다.</b><br>
  터미널도, git도, 다른 노트 앱도 필요 없는 데스크톱 앱.
</p>

<p align="center">
  <a href="#화면">화면</a> ·
  <a href="#시작하기">시작하기</a> ·
  <a href="#기능">기능</a> ·
  <a href="#자주-묻는-질문">자주 묻는 질문</a> ·
  <a href="#개발">개발</a>
</p>

<p align="center">
  <a href="LICENSE"><img alt="MIT License" src="https://img.shields.io/badge/license-MIT-FF8A3D?labelColor=20242C"></a>
  <img alt="macOS arm64 · Windows x64" src="https://img.shields.io/badge/macOS_arm64_·_Windows_x64-20242C?labelColor=20242C&color=20242C">
  <img alt="Claude Code · Codex" src="https://img.shields.io/badge/engine-Claude_Code_·_Codex-FF8A3D?labelColor=20242C">
  <a href="README.en.md"><img alt="English" src="https://img.shields.io/badge/README-English-20242C?labelColor=20242C&color=20242C"></a>
</p>

**Doki 는 읽은 것을 AI가 위키로 엮고, 사람이 승인한 것만 남기는 개인 위키 앱입니다.** Claude·Codex·pi·OpenCode 중 하나를 연결하고
자료를 끌어다 놓으면, AI가 링크로 이어진 위키 페이지를 쓰고 사람이 하나씩 확인합니다.

- **터미널 없이.** Claude·Codex CLI 는 앱이 직접 설치하고 로그인까지 이어 줍니다. 다른 선행 설치가 없어요. (pi·OpenCode 는 쓸 AI 제공자 로그인만 터미널에서 한 번 합니다.)
- **내 계정, 서버 없음.** 내 AI 구독과 GitHub 계정으로 돌고, 이 프로젝트는 서버·구독·결제를 두지 않습니다.
- **보관함은 git 저장소.** 모든 변경이 커밋이라 언제든 되돌릴 수 있고, 내용은 평범한 마크다운 파일이라 내 컴퓨터에 그대로 남습니다.
- **위키는 승인한 것만.** AI가 만든 위키 페이지는 사람이 승인해야 들어갑니다. 내 노트·계획은 바로 쓰이고, 언제든 되돌릴 수 있어요.
- **팀으로도.** GitHub 로그인 하나로 팀 저장소에 올리고, 받고, 확인 요청(PR)을 엽니다.
- **한국어 · English.** 화면 언어를 설정에서 바꿀 수 있어요.

## 화면

<p align="center">
  <img src="docs/media/graph-growth.gif" alt="위키가 링크를 따라 한 점에서 2,359쪽으로 자라는 3D 그래프" width="720">
</p>
<p align="center"><sub>그래프의 <b>성장 재생</b> — 위키가 실제 링크를 따라 한 점에서 전체로 자랍니다.</sub></p>

### 읽고 쓰기

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/ko-doc-dark.png">
    <img src="docs/media/ko-doc-light.png" alt="왼쪽 파일 트리, 가운데 위키 문서, 오른쪽 채팅 칸" width="860">
  </picture>
</p>

왼쪽 파일 트리, 가운데 문서, 오른쪽 채팅 칸. 문서는 읽으면서 바로 고치는 라이브 미리보기 편집기이고, `[[링크]]` 는 마우스를 올리면 그 페이지 앞부분이 곁에 뜹니다.
오른쪽 채팅에는 "클리핑 처리해줘" 처럼 말로 일을 시킵니다. 답은 되돌리기 카드와 함께 파일로 남아요.

### 찾기와 그래프

<p align="center">
  <img src="docs/media/ko-search.png" alt="키워드 검색 결과와 강조된 스니펫" width="49%">
  <img src="docs/media/ko-graph.png" alt="wikilink 로 이어진 페이지를 3D 로 그린 그래프" width="49%">
</p>
<p align="center"><sub>한글 부분 일치 키워드 검색 · 링크로 이어진 페이지의 3D 그래프</sub></p>

검색은 문서를 내용으로, PDF·그림 같은 파일을 이름으로 찾습니다. 그래프는 많이 이어진 페이지일수록 크고 밝게 보이고,
점을 누르면 그 페이지를 옆 칸에 엽니다.

> 위 화면은 AI 에이전트 운영 노트 80여 쪽으로 만든 예시 보관함입니다.

## 시작하기

**설치본으로** — [Releases](https://github.com/lemoncloud-io/doki-app/releases) 에서 mac(`.dmg`) 또는 Windows(`setup.exe`)를 받아 설치하세요. 첫 실행은 질문 하나("무엇을 정리하고 싶으세요?"), AI 연결, 보관함 만들기 순으로 안내합니다. GitHub 로그인은 나중에 해도 돼요. 자세한 설치·삭제는 [아래](#설치와-삭제).

**소스에서** — Node 22, pnpm 10, Rust 툴체인(`pnpm dev` 가 `tauri dev` 를 돌린다).

```sh
pnpm install
pnpm dev   # tauri dev
```

기여는 [CONTRIBUTING.md](CONTRIBUTING.md), 취약점 제보는 [SECURITY.md](SECURITY.md). 사용자·제품 전제는 [PRODUCT.md](PRODUCT.md), 화면 설계는 [DESIGN.md](DESIGN.md), 설계 결정 기록은 [`docs/decisions/`](docs/decisions).

## 기능

**시작과 보관함**

- 첫 실행 다섯 단계 안내 — 창 전체를 덮는 좌우 반반 화면이 한 화면에 질문 하나씩 묻는다(왼쪽 질문과 칩·카드 단추, 아래 단계 막대와 뒤로/계속, 오른쪽 Doki 화면 그림). 단계는 무엇을 정리할지, AI 연결(Claude Code·Codex CLI 설치와 로그인을 앱이 대신), GitHub 로그인, 보관함 만들기, GitHub에 올리기. GitHub 에 로그인했으면 보관함 원본(`lemoncloud-io/doki`)으로 내 비공개 저장소(`doki`, 겹치면 `doki-2`…)까지 만들어 받아 엽니다 — 원본이 안 보이면 앱 뼈대로 만들어 새 비공개 저장소에 올립니다. GitHub 은 선택이라 건너뛸 수 있고(건너뛴 단계는 체크 대신 빈 원), 끝낸 단계는 머리를 눌러 다시 열어 고칩니다. 준비를 마치면 준비 단계는 접힌 한 줄이 되고 처음 2걸음이 앞에 섭니다
- AI 고르기 — Claude·Codex 에 더해 pi·OpenCode 를 고를 수 있다. pi·OpenCode 는 제공자마다 로그인이 따로라 "쓸 수 있는 모델이 있나"로 준비를 보고, 없으면 터미널에 붙여 넣을 한 줄(`pi` 뒤 `/login` · `opencode auth login`)을 보인다. 모델은 그 AI 프로그램이 알려 주는 목록에서 고른다. 이 컴퓨터에 ollama 가 켜져 있으면 도구를 쓰는 로컬 모델이 `ollama/<이름> · 이 컴퓨터` 로 목록에 붙고, 앱이 실행마다 덧씌워 넘긴다(pi·OpenCode 설정 파일은 건드리지 않는다). 다른 모델이 없으면 첫 로컬 모델로 돈다. 위키 초안·점검·고치기는 읽기 전용으로, 채팅은 대화마다 켜 둔 세션(pi `--mode rpc` · `opencode serve` 127.0.0.1·대화마다 비밀번호)으로 돌고, 쓰기·명령·MCP 는 승인 카드로 묻는다
- 사용 안내 — 사이드바 아래(설정 위)와 시작하기의 처음 2걸음 끝에서 여는 한 장. 자료 넣기 → 위키 초안 → 승인 → 채팅으로 묻기 흐름(걸음마다 그 화면으로 가는 단추), 화면 둘러보기, 자주 묻는 질문을 담는다. 준비가 안 끝났으면 맨 위에서 시작하기로 보낸다(첫 실행은 사용 안내가 아니라 첫 실행 덮개로 연다)
- 소개 투어 — 앱 화면 그림과 두 줄 설명으로 보관함·자료 넣기·위키 초안·승인·채팅·고른 글로 묻기·팀과 나누기를 일곱 장에 보인다. 첫 준비를 마치면 한 번 저절로 뜨고, 사용 안내의 "소개 투어 보기"와 사이드바 아래 둘러보기 알약에서 다시 연다
- 보관함은 git 저장소 — 모든 변경이 커밋으로 남고, 문서마다 기록 보기·비교·되돌리기
- 쓰던 노트 폴더(마크다운)를 그대로 열거나, 있던 파일은 건드리지 않고 보관함으로 바꾸기
- 앱 뼈대도 템플릿처럼 `areas/`(일일 노트·주간 보고·아이디어)와 그 양식을 싣고, 개인 노트 자리 `private/` 는 git 이 무시해 커밋·공유되지 않는다

**자료와 위키화**

- 자료 넣기 — 글·URL·PDF·한글(hwp·hwpx)·워드·엑셀·파워포인트를 글로 바꿔 보관, 웹 탭에서 보던 페이지 바로 담기
- 위키화 — AI 가 작업 브랜치에 위키 초안을 쓰고, 사람이 페이지마다 읽고 승인한 것만 위키에 들어간다. 초안을 쓰는 동안 오른쪽 칸의 초안 단계 줄에서 "과정 보기"를 누르면 자료마다의 형편(기다림·쓰는 중·마침·건너뜀, 만든 페이지 제목)과 AI가 지금 쓰는 글이 펼쳐진다 — 글은 Claude·pi 면 쓰는 대로 흐르고, Codex·OpenCode 는 자료 하나를 다 쓴 뒤 한 번에 보인다. 링크가 하나도 없는 새 페이지는 `## Connections` 에 주제 페이지 링크를 달아 점검에 외톨이로 잡히지 않는다. INDEX·주제 목록에는 템플릿 꼴(`[[wiki/…|제목]]`, 새 주제 제목은 `Desktop App` 처럼)으로 적고, 거절로 가리킬 페이지가 없어진 새 주제 페이지는 승인 때 지운다. 승인을 기다리는 동안 사람이 직접 고친 페이지는 거절하면 고친 내용까지 사라지므로 목록에 "직접 고침" 표시를 달고 거절 단추를 잠근다(확정도 막는다). 넣기 확인은 머리 단추 아래에 떠서 목록을 밀지 않고, 읽기로 옆 칸에 연 초안은 그 자리에서 포함·빼기를 고르고, 넣은 뒤에는 닫는다. 넣기 확인은 아직 안 읽은 페이지 수를 먼저 말하고, 모두 빼면 단추가 "초안 버리기"로 바뀐다. 넣은 뒤 결과 카드는 채팅으로 물어보라고 안내한다
- 점검 — 구조 검사와 AI 점검(모순·오래된 내용·빠진 페이지·같은 내용), 같은 내용 두 페이지 합치기. AI 점검이 찾은 것은 같은 탭의 검토 항목으로 남는다

**읽고 쓰기**

- 라이브 미리보기 편집기 — `[[` 자동완성, 템플릿, 그림 붙여넣기, 고른 글을 AI 로 고치기
- 링크 미리보기, 여기를 가리키는 페이지·끊긴 링크·링크 없이 이름만 적은 곳 모음(INDEX·README 같은 길잡이 문서 이름은 대소문자까지 같은 곳만)
- 탭·좌우 분할·웹 탭, 태그, ⌘K·⌘P 단축키
- 그림·PDF·소리·영상·워드·파워포인트 미리보기, Bases(`.base`) 파일을 표·카드·목록·칸반으로 보기(지도 보기는 같은 문서를 표로)

**찾기와 그래프**

- 한글 부분 일치 키워드 검색(BM25), 태그·파일 종류로 거르기
- 3D 링크 그래프와 성장 재생

**채팅**

- 오른쪽 칸에 늘 열려 있다(⌘J). 대화마다 AI 세션을 켜 두어 앞 대화를 기억한다
- `@` 로 문서 붙이기, 그림 붙여넣기, GitHub PR·이슈·웹 주소 읽기, `/` 빠른 명령, 외부 도구 연결(MCP 서버 — 켠 서버의 도구는 Claude·Codex 는 묻지 않고 쓰고, pi·OpenCode 는 승인 카드로 묻는다)
- 답이 쓴 파일은 카드에서 검토하고 곳마다 되돌리기, 범위 밖 도구는 승인 카드로 묻기
- 입력칸 아래에 지금 쓰는 AI·모델과 묻는 방식(설정 값)을 한 줄로 보인다 — 누르면 설정의 채팅 묶음으로
- 답 턴 — 도구를 쓴 답은 위에 "N단계 실행" 접힌 한 줄(펴면 단계마다 한 줄), 아래에 걸린 시간, 다음 행동은 제목·설명이 있는 카드(위키 초안 만들기·자료 넣기 등). 입력칸 아래 줄 왼쪽은 AI 연결 상태다
- 고른 글로 묻기 — 문서를 읽다 글을 고르면 그 위 "채팅에 묻기"로 입력칸 위 칩에 싣고, 보낸 질문에도 칩으로 남는다(AI 에는 질문 뒤 인용으로 간다)
- 보관함 도구 열기 — 보관함이 실행 방법까지 적어 둔 로컬 도구(볼트 뷰어 등)는 "볼트 뷰어 열어줘" 처럼 쓰면 입력칸 위에 "열기" 단추가 뜬다(AI 프로그램 없이도). 채팅 AI 가 열자고 해도 같은 길이다. 처음 한 번은 실행할 명령을 보여 주고 묻고, 도구 파일이 바뀌면 다시 묻는다. 준비되면 웹 탭으로 열고, 이미 떠 있으면 탭만 연다. 앱을 끄면 함께 끈다

**팀**

- GitHub 로그인 하나로 팀 보관함 만들기·초대·들어가기
- 팀 변경 알림과 한 번에 받기(위키화 직전에도 먼저 받고, 못 받으면 받지 않고 진행할지 묻는다), 내 수정은 확인 요청(PR)으로 — 혼자 쓰는 저장소는 바로 올린다
- 승인한 위키도 GitHub 으로 — 혼자 쓰는 저장소는 받은 뒤 바로 올리고, 팀 저장소는 확인 요청(PR)을 연다. 승인을 되돌리면 그 요청을 닫는다(공개 저장소에는 올리지 않는다)
- 공개 저장소에는 올리지 않는다

**그 밖**

- 다른 AI 에서 이 보관함 쓰기 — 설정에서 Claude Code·Claude 앱·Codex 에 보관함 읽기 도구(MCP: 검색·문서 읽기·백링크·목록)를 보관함마다 따로 연결하거나 끊고(다른 보관함 연결은 그대로), 이 보관함이 연결돼 있는지 본다
- 한국어·영어 화면, 라이트·다크 테마, 앱 업데이트, 이 컴퓨터에만 남는 진단 기록과 내보내기

## 자주 묻는 질문

<details>
<summary><b>무료인가요?</b></summary>

앱은 MIT 라이선스 오픈소스라 무료입니다. AI 는 내가 쓰는 Claude·Codex 계정이나 pi·OpenCode 로 연결한 AI 제공자, 이 컴퓨터의 ollama 로 돌고, 이 프로젝트는 따로 구독·결제를 받지 않습니다.

</details>

<details>
<summary><b>내 자료는 어디에 저장되나요?</b></summary>

보관함은 내 컴퓨터의 폴더(git 저장소)입니다. 이 프로젝트에는 서버가 없어요. 밖으로 나가는 것은 AI 프로그램에 보내는 질문·문서와,
GitHub 에 올리기를 고른 보관함뿐입니다. 공개 저장소에는 올리지 않습니다.

</details>

<details>
<summary><b>AI 가 위키를 잘못 고치면요?</b></summary>

위키화는 따로 떼어 둔 작업 공간에서 돌고, 사람이 승인한 페이지만 위키에 들어갑니다. 거절한 페이지는 원래대로 돌아가고,
넣은 직후에는 되돌리기가 있습니다. 모든 변경이 커밋이라 문서 기록에서 예전 버전으로 돌아갈 수도 있어요.

</details>

<details>
<summary><b>다른 노트 앱이 있어야 하나요?</b></summary>

아니요. 읽고 쓰고 찾는 것, Bases 표·카드 보기까지 앱 하나로 됩니다. 쓰던 노트 폴더(마크다운)를 앱에서 열 수도 있어요.

</details>

<details>
<summary><b>어떤 컴퓨터에서 되나요?</b></summary>

Apple Silicon mac(arm64)과 Windows x64 입니다. Intel mac·Linux 설치본은 없습니다.

</details>

## 설치와 삭제

**mac** — dmg 를 열어 앱을 `Applications` 로 옮기세요(설치 창 배경의 화살표대로 끌어 놓으면 됩니다). 지울 때는 앱을 휴지통으로 옮기면 됩니다.

**Windows** — `setup.exe` 를 실행하세요. 관리자 권한은 필요 없습니다. 아직 코드 서명이 없어서 SmartScreen 경고가 뜨면
"추가 정보 → 실행" 을 누르세요. 지울 때는 "프로그램 추가/제거" 를 쓰면 됩니다.

Claude·Codex CLI 는 설치본에 들어 있지 않고 첫 화면의 "설치" 버튼으로 받습니다. 지워도 보관함 폴더와 직접 설치한 CLI 는
건드리지 않습니다. 앱이 설치한 CLI 까지 지우는 언인스톨러는 Tauri 판으로 옮기는 중입니다 —
[`docs/RELEASE.md`](docs/RELEASE.md) § 언인스톨, 옛 절차는 [`docs/INSTALL-TEST.md`](docs/INSTALL-TEST.md).

## 개발

```sh
pnpm install
pnpm dev                # 개발 창 (tauri dev — Rust 툴체인 필요)
pnpm lint
pnpm typecheck
pnpm test               # vitest (렌더러·shared)
pnpm test:e2e           # 렌더러를 가짜 백엔드 위에 띄운 웹 e2e (Playwright, Chrome)
cargo test --workspace  # Rust 크레이트·src-tauri
pnpm exec tauri build   # 설치본 (릴리스 절차는 docs/RELEASE.md)
```

- **CI** — main 으로 가는 PR 마다 `ci.yml`(macOS: lint·typecheck·vitest·웹 e2e)과 `rust.yml`(macOS·Windows: cargo test)을
  돌립니다. 통과해야 머지됩니다.
- **웹 e2e** — 앱 대신 렌더러를 브라우저에 띄우고 백엔드는 `e2e-web/app/fake-backend.ts` 가짜가 맡습니다. 화면 이동은
  `e2e-web/specs/helpers.ts` 함수로만 합니다.
- **git·Python 없이 동작** — 앱은 git 을 번들하고(`node scripts/fetch-git.mjs`), 병합 전 검증은 Rust
  (`crates/doki-verify`)가 합니다. 개발 PC 의 `python3` 는 원본 `vault_verify.py` 와 결과를 비교하는 테스트에서만 씁니다.

더 자세한 구조와 규칙은 [CLAUDE.md](CLAUDE.md) 와 [CONTRIBUTING.md](CONTRIBUTING.md) 를 보세요.