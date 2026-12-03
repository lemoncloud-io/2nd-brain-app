# 보관함 미니앱 형식

보관함에 빌드된 작은 웹 앱을 넣어 두면 Doki(Tauri 판)가 지식 관리 → **미니앱** 구역에 보이고, 따로 창에서 연다.
Doki 는 빌드하지 않는다 — 이미 빌드된 `dist/` 와 `manifest.json` 만 읽는다(결정 = `docs/decisions/2026-11-30-electron-to-tauri-rust.md`, grilling Q14).
knowledge-viewer 같은 다른 도구도 같은 폴더·같은 형식을 읽을 수 있다(grilling Q18 공존).

정본 코드: `crates/doki-miniapp`(형식·서빙) · `src-tauri/src/miniapp.rs`(창·프로토콜·IPC 거절). 예제: `test/fixtures/mini-app-hello/`.

## 자리

```
<보관함>/.doki/apps/<id>/
  manifest.json
  dist/
    index.html        ← entry
    assets/…
```

- 폴더 이름이 앱 id 다. 점 폴더라 문서 목록·위키 검사에 섞이지 않고, git 에는 실려 팀이 같이 받는다.
- 점으로 시작하는 폴더는 건너뛴다. 목록은 id 순 100개까지.

## manifest.json

```json
{
  "manifestVersion": 1,
  "id": "hello",
  "title": "Hello mini app",
  "entry": "index.html",
  "permissions": []
}
```

| 필드 | 필수 | 규칙 |
|---|---|---|
| `manifestVersion` | 예 | `1` 만 |
| `id` | 예 | 폴더 이름과 같다. 소문자·숫자·`-`, 1~40자, 앞뒤는 `-` 아님 — 창 이름·주소 호스트가 된다 |
| `title` | 예 | 앞뒤 공백을 뺀 1~100자, 제어 문자 없음 — 목록·창 제목 |
| `entry` | 아니오 | `dist/` 안 상대경로, 기본 `index.html`. `.html`·`.htm` 이고 파일이 있어야 한다. `..`·`.`·빈 조각·`\`·`:`·앞 `/` 금지 |
| `permissions` | 아니오 | 문자열 배열. **v1 이 아는 권한은 없다** — 모르는 권한을 적은 앱은 열지 않는다(나중 판의 권한을 지금 판이 빼고 몰래 열지 않게) |

`manifest.json` 은 64KB 까지. 틀린 앱은 목록에 "열 수 없는 미니앱" 으로 까닭과 함께 남고, 다른 앱은 그대로 열린다.
까닭 종류: missing · too-large · not-json · version · bad-id · id-mismatch · bad-title · bad-entry · entry-missing · no-dist · unsupported-permission · not-inside.

## dist 규칙

- 상대경로로 서로를 부른다(`./assets/app.js`). 앱의 주소 뿌리는 `/` 가 아니라 앱 출처다 — Vite 는 `base: './'` 로 빌드한다.
- 파일 하나 20MB 까지. 심링크는 `dist/` 안을 가리킬 때만 읽힌다. 앱 폴더나 `dist/` 가 심링크로 보관함·앱 폴더 밖을 가리키면 앱 전체가 not-inside.
- 알려진 확장자(html·js·mjs·css·json·map·txt·svg·png·jpg·gif·webp·ico·woff·woff2·ttf·otf·wasm·mp3·mp4·webm)는 그 형식으로, 나머지는 `application/octet-stream`.

## 띄우기·격리

- 창 하나에 앱 하나. 창 이름 `miniapp-<id>`, 주소 `doki-app://<id>/<entry>`(Windows WebView2 는 `http://doki-app.<id>/`). 앱마다 출처가 따로라 저장소(localStorage 등)를 나누지 않는다.
- `doki-app://` 는 **묻는 창의 앱 id 와 주소 호스트가 같을 때만** 그 앱 `dist/` 안 파일을 준다. 다른 앱 주소·앱 창·웹 탭이 물으면 403, `dist/` 밖(`..`·인코딩한 `..`·심링크)은 403, 없으면 404.
- 미니앱 창은 보관함 프로토콜(`vault://`)로 문서를 읽지 못한다(앱 창만 허용).
- 앱 명령(IPC)은 닿지 않는다: 미니앱 창은 capability 에 없어 Tauri 권한이 거절하고, 그것을 지나도 명령 처리기가 `miniapp-` 창의 호출을 모두 거절한다.
- 모든 응답에 CSP: `default-src 'self'`, `connect-src 'self'`, `frame-src 'none'`, `form-action 'none'` 등 — 앱은 자기 파일만 읽고 밖으로 내보내지 않는다(외부 API·CDN 불가, 필요한 것은 dist 에 싣는다).
- 이동은 자기 출처와 `about:blank` 만, 새 창(`window.open`·`target=_blank`)은 열지 않는다.

## 아직 없는 것(v1)

권한(보관함 읽기 등)·앱과 Doki 사이 메시지·앱 아이콘·설치 단추는 없다. 생기면 `permissions` 에 이름을 더하고 이 문서와 `PERMISSIONS`(doki-miniapp)를 같이 고친다.
