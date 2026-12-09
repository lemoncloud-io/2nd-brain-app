# Doki — 로고 사용 가이드

이 폴더는 `scripts/brand-kit.mjs` 가 만든다. 그림을 손으로 고치지 않고 스크립트를 고쳐 다시 만든다
(`BRAND_PYTHON=<fonttools·uharfbuzz 가 있는 python> node scripts/brand-kit.mjs`).
로고 그림의 정본은 앱 `src/renderer/src/lib/logo.ts` 와 랜딩(`doki-landing-front` `src/index.html` 의 `#i-mark`)이고, 이 키트는 같은 좌표를 쓴다.

## 1. 로고

**구성:** 184 단위 정사각 안에 한 변 120, 모서리 반지름 30 인 둥근 사각 세 장을 32 씩 대각선으로 비켜 겹친다.
뒤에서 앞으로 Coral(왼쪽 위) · Saffron · Teal(오른쪽 아래) 순서이고, 뒤 두 장은 불투명도 0.92 라 겹친 자리가 비친다.

| 버전 | 파일 | 쓰는 곳 |
|---|---|---|
| 가로 락업 (기본) | `lockups/doki-horizontal-light.svg` · `-dark.svg` | 웹 헤더, 문서, 소개 자료 |
| 세로 락업 | `lockups/doki-stacked-light.svg` · `-dark.svg` | 정사각에 가까운 자리, 스플래시 |
| 워드마크만 | `lockups/doki-wordmark.svg` | 심볼이 이미 보이는 자리 |
| 심볼 | `symbol/doki-symbol.svg` | 앱 안 로고, 아바타 |
| 타일 심볼 | `symbol/doki-symbol-tile.svg` | 바탕을 고를 수 없는 자리(파비콘·SNS 프로필) |
| 단색 | `symbol/doki-symbol-black.svg` · `-white.svg` | 인쇄 1도, 각인, 워터마크 |
| PNG | `symbol/png/<이름>-64.png` · `-512.png` | SVG 를 못 쓰는 자리 |

`-light` 는 밝은 바탕용(글자 Ink), `-dark` 는 어두운 바탕용(글자 Paper)이다. 심볼 색은 두 바탕에서 같다.
단색 심볼은 한 색이면 장이 뭉치므로 앞 장 둘레를 8 단위 파내 장을 가른다. 파낸 자리는 투명이라 어느 바탕에도 놓인다.

## 2. 여백

로고 둘레에 **X** 만큼 비워 둔다. X = 심볼 너비의 1/4 이다. 로고가 커지면 X 도 같은 비율로 커진다.

## 3. 최소 크기

| 버전 | 화면 |
|---|---|
| 가로 락업 | 높이 20px |
| 세로 락업 | 너비 64px |
| 심볼·타일 심볼 | 16px |
| 단색 심볼 | 24px — 16px 에서는 장 사이 틈이 거의 사라진다 |

심볼·타일·단색을 16·24·32px 로 렌더해 확인했다. 락업 최소 크기와 인쇄 크기는 권장값이고 실물로 확인하지 않았다.

## 4. 색

| 이름 | 역할 | HEX |
|---|---|---|
| Coral | 로고 맨 뒤 장, 앱의 주 색 | `#FF6B4A` |
| Saffron | 로고 가운데 장, 형광펜 | `#FFC43D` |
| Teal | 로고 맨 앞 장, 완료·바뀜 | `#2BA5A0` |
| Paper | 밝은 바탕, 어두운 바탕 위 글자 | `#F6EFE2` |
| Ink | 밝은 바탕 위 글자 | `#161716` |
| Night | 어두운 바탕 | `#0C0D0C` |

- 값은 랜딩 `site.config.json` `theme` 과 같다. 앱 화면 토큰은 `DESIGN.md` § 토큰 이 정본이다.
- 대비 (WCAG): Ink/Paper 15.72:1 · Paper/Night 17.03:1 · Coral/Paper 2.46:1 · Teal/Paper 2.63:1 · Saffron/Paper 1.39:1 ·
  Coral/Night 6.91:1 · Teal/Night 6.48:1 · Saffron/Night 12.25:1.
  → **로고 세 색은 밝은 바탕 위 글자색으로 쓰지 않는다.** 밝은 바탕에서는 면으로만 쓰고, 그 위 글자는 Ink 로 쓴다.

**허용하는 로고·바탕 조합:**
- 컬러 + Ink 글자(`-light`): 흰색·Paper 바탕 위
- 컬러 + Paper 글자(`-dark`): Night·검정 바탕 위
- 단색 검정: 흰 바탕 위
- 단색 흰색: Night·사진의 어두운 면 위
- 사진 위: 차분한 영역에만 놓고, 복잡하면 타일 심볼로 놓는다

## 5. 글꼴

- 워드마크: Pretendard Variable, 굵기 760, 자간 -0.04em(랜딩 헤더 `.brand` 와 같다). harfbuzz 로 커닝을 넣어 조판한 뒤
  윤곽선(path)으로 바꿨다. 타이핑해서 다시 만들지 않는다.
- 가로 락업 비율은 랜딩 헤더를 따른다: 로고 26 · 간격 10 · 글자 크기 20. 대문자 높이의 가운데를 로고 가운데에 맞춘다.
- 세로 락업은 글자 크기가 로고의 1/2, 로고와 대문자 사이가 로고의 1/4 이다.
- 본문·UI: Pretendard(앱이 번들한다). 라이선스는 SIL OFL 1.1 이라 로고에 쓸 수 있다.

## 6. 앱·웹 아이콘

이 폴더에 복사본을 두지 않는다.

- 앱 아이콘: `src-tauri/icons/` 가 정본이다(`app-icon.svg` · `icon.icns` · `icon.ico` · PNG). `tauri.conf.json` 의 `bundle.icon` 이 이 파일들을 가리킨다.
- 웹 아이콘(파비콘·PWA): 랜딩 레포 `doki-landing-front` 의 `src/` 가 정본이다(`favicon.svg` · `favicon.ico` · `icon-192/512.png` · `maskable-512.png` · `site.webmanifest`).

## 7. 하지 말 것

- 늘리거나 찌그러뜨리지 않는다. 돌리지 않는다.
- 장의 순서(Coral 뒤 · Teal 앞)와 겹치는 방향(왼쪽 위 → 오른쪽 아래)을 바꾸지 않는다.
- 팔레트 밖 색을 쓰지 않는다. 그림자·외곽선·그라데이션·광택을 더하지 않는다.
- 락업 안 심볼과 글자의 크기·간격을 바꾸지 않는다.
- 복잡한 사진 위에 맨몸으로 올리지 않는다.

## 8. 아직 안 한 것

- 상표 검색 (KIPRIS·USPTO·역이미지 검색)
- 인쇄용 PDF·AI·EPS 마스터와 CMYK·Pantone 대응
