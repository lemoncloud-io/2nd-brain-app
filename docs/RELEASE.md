# 릴리스

설치본을 만들어 팀에 전하는 절차. `v*` 태그를 올리면 `.github/workflows/release.yml` 이 Tauri 판 mac·Windows 설치본, 업데이트 묶음과
그 서명, 업데이트 목록(`latest.json`)을 이 레포의 **draft** Release 에 올린다. 공개는 사람이 draft 를 풀어서 한다.

레포가 private 인 동안 앱의 자동 업데이트는 꺼져 있다 — Tauri 판 앱에는 아직 업데이트 확인 기능(`tauri-plugin-updater`)을 넣지 않았다.
릴리스는 공개 전환 때 바로 켤 수 있게 서명된 업데이트 묶음과 `latest.json` 을 미리 만든다(`src-tauri/tauri.conf.json` `plugins.updater` 의
공개 키·피드 주소). 앱이 private 레포를 읽으려면 토큰을 앱에 넣어야 하고, 그건 유출이다
(결정 기록: `docs/decisions/2026-09-27-release-updater-off-while-private.md`).

## 릴리스 내기

1. `src-tauri/tauri.conf.json` 과 `package.json` 의 `version` 을 같이 올려 main 에 머지한다.
2. 같은 버전으로 태그를 올린다: `git tag v0.2.0 && git push origin v0.2.0`.
   태그가 `v` + 두 version 과 다르면 `prepare` 잡이 멈춘다. 이미 공개된 릴리스의 태그면 역시 멈춘다.
3. Actions `release` 가 끝나면 Releases 에 `v0.2.0` draft 가 있다. `assets` 잡이 아래가 다 올라갔는지 이미 확인했다.

   | 파일                                      | 무엇                                                                  |
   | ----------------------------------------- | --------------------------------------------------------------------- |
   | `Doki_<버전>_aarch64.dmg`                 | mac 설치본                                                            |
   | `Doki_<버전>_aarch64.app.tar.gz` · `.sig` | mac 업데이트 묶음과 서명                                              |
   | `Doki_<버전>_x64-setup.exe` · `.sig`      | Windows 설치본(업데이트 묶음 겸)과 서명                               |
   | `latest.json`                             | 업데이트 목록 — `scripts/updater-manifest.mjs` 가 두 서명을 모아 쓴다 |

4. 설치본을 한 번 깔아 본다(`docs/INSTALL-TEST.md`). 괜찮으면 draft 를 그대로 두고 설치본 파일을 팀에 전한다.

mac 서명 비밀값이 비어 있으면 ad-hoc 서명, Windows 는 서명 없이 올라가고 잡 로그에 경고가 남는다.
이 설치본은 Gatekeeper·SmartScreen 경고를 띄운다(우회 방법은 `docs/INSTALL-TEST.md`).
업데이트 서명 키가 없으면 두 빌드 잡이 처음에 멈춘다 — 서명 없는 업데이트 묶음은 앱이 받지 않는다.

설치본에 실리는 것(`tauri.conf.json` `bundle.resources`): 번들 git(`node scripts/fetch-git.mjs` 가 받는다 — 로컬에서
`pnpm exec tauri build` 전에도 먼저 돌린다), 보관함 뼈대(`resources/vault-kit/…/vault-skeleton`), 제3자 고지
(`src-tauri/licenses/` — git 은 GPL-2.0 이라 전문과 소스 위치를 같이 싣는다). 보관함 MCP 서버 `doki-mcp` 는
`node scripts/stage-mcp.mjs` 가 릴리스 빌드해 `src-tauri/binaries/` 에 두고, `tauri build --config src-tauri/tauri.release.conf.json` 이
앱 실행 파일 옆에 싣는다(개발 설정에는 넣지 않는다 — 파일이 없으면 `cargo build`·`cargo test` 가 멈춘다). Windows 설치본은 WebView2 가 없는 PC 에서도
설치되게 부트스트래퍼를 품는다(`webviewInstallMode: embedBootstrapper`), 설치는 사용자별(`%LOCALAPPDATA%\Doki`)이다.

## 설치 창(DMG) 배경

mac 설치 창(660×400)은 위쪽 어두운 하늘에 랜딩 첫 화면의 예시 위키 파티클을, 아래 종이색 바닥에 Doki 아이콘 → Applications 자리를 보인다.
그림은 `src-tauri/dmg/background.tiff`(1x·2x 두 장을 묶은 것 — 레티나에서 번지지 않게)다.
Finder 는 아이콘 이름을 늘 검은 글자로 그려서 이름이 서는 아래쪽은 밝아야 한다.
크기·아이콘 자리는 `src-tauri/tauri.conf.json` `bundle.macOS.dmg` 에 있고 `src-tauri/tests/release_config.rs` 가
그림 크기와 맞는지 본다. 문구·자리를 바꾸면 `node scripts/dmg-background.mjs` 로 다시 그린다(설치된 Google Chrome·mac `tiffutil` 로 그린다).
손으로 볼 때는 `CI` 없이 `pnpm exec tauri build --bundles dmg` 로 만든 dmg 를 연다. 배경·아이콘 자리는 빌드 때 Finder AppleScript 가 dmg 루트 `.DS_Store` 에 적는데,
Tauri 는 `CI=true` 면 그 단계를 건너뛴다 — 그래서 `release.yml` 이 `TAURI_BUNDLER_DMG_IGNORE_CI=true` 를 주고, 빌드 뒤
dmg 를 마운트해 `.DS_Store`·배경 그림이 있는지 확인한다(없으면 릴리스 실패). 0.2.4 까지의 dmg 는 이 단계가 빠져 맨 Finder 창으로 떴다.

## 한 번 할 일 — 서명 준비

GitHub 설정에서 사람이 한다. 코드에는 없다.

1. **environment `release`** — Settings → Environments 에서 만들고 **필수 리뷰어**를 둔다. mac·Windows 빌드 잡이 이 environment 에서
   돌아서, 리뷰어가 승인해야 서명 비밀값을 읽는다.
2. **`v*` 태그 보호** — Settings → Rules 에서 태그 ruleset 으로 `v*` 생성·삭제를 관리자만 하게 한다.
3. **업데이트 서명 키** — `pnpm exec tauri signer generate -w <키 파일>` 로 만든 개인 키를 environment `release` 비밀값에 넣는다
   (레포 비밀값이 아니다 — 공개 뒤에는 이 키가 자동 업데이트의 신뢰 뿌리다).
   공개 키는 `src-tauri/tauri.conf.json` `plugins.updater.pubkey` 에 있다 — 키를 새로 만들면 공개 키도 같이 바꾼다
   (이미 설치된 앱은 옛 공개 키로 확인하므로, 공개 뒤에는 키를 바꾸지 않는다).

   | 이름                                 | 내용                                    |
   | ------------------------------------ | --------------------------------------- |
   | `TAURI_SIGNING_PRIVATE_KEY`          | 개인 키 파일 **내용**                   |
   | `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | 그 키의 암호(없이 만들었으면 비워 둔다) |

4. **mac 비밀값** — environment `release` 에 넣는다(레포 비밀값이 아니다).

   | 이름                   | 내용                                                                                     |
   | ---------------------- | ---------------------------------------------------------------------------------------- |
   | `MAC_CSC_NAME`         | 인증서 이름. 예: `Developer ID Application: <법인> (<TEAMID>)` — 접두어는 없어도 된다    |
   | `MAC_CSC_LINK`         | Developer ID Application 인증서 `.p12` 의 base64                                         |
   | `MAC_CSC_KEY_PASSWORD` | 그 `.p12` 암호                                                                           |
   | `APPLE_API_KEY`        | App Store Connect API 키 `.p8` 파일 **내용** — 워크플로가 임시 파일로 쓰고 끝나면 지운다 |
   | `APPLE_API_KEY_ID`     | 그 키의 ID                                                                               |
   | `APPLE_API_ISSUER`     | Issuer ID                                                                                |

   워크플로는 인증서를 임시 키체인에 넣고, **Tauri 빌드 전에** 번들 git 안의 Mach-O 를 전부 hardened runtime 으로 서명한다 —
   Tauri 는 resources 안 실행 파일을 서명하지 않아서, 그대로 두면 공증이 거절한다. 그 뒤 `tauri build` 가 앱을 서명하고
   `APPLE_API_*` 가 다 있으면 공증한다. `MAC_CSC_*` 만 있으면 서명만 하고 공증은 건너뛴다(경고).
   공증까지 되면 `Verify the signature and notarization` 스텝이 `Doki.app` 에 `codesign --verify --deep --strict`·`xcrun stapler validate`·`spctl` 을
   돌린다. Tauri 는 `.app` 만 공증·스테이플하고 dmg 는 서명만 한다 — 손으로 볼 때도 dmg 를 마운트해 안의 `Doki.app` 에 `stapler validate` 를 쓴다.

## Windows 서명 — 아직 없음

인증서 종류를 정해야 붙일 수 있다. 2023-06 부터 코드 서명 키는 하드웨어(HSM)에만 둘 수 있어 `.pfx` 파일 방식은 없다.

- **Azure Trusted Signing** — Tauri 는 `bundle.windows.signCommand` 로 서명 도구를 부른다. 한국 법인이 가입 자격이 되는지는 미검증.
- **클라우드 HSM 인증서**(SSL.com eSigner·DigiCert KeyLocker 등) — 벤더 서명 도구를 같은 `signCommand` 로 부른다.

정하면 `release.yml` `windows` 잡에 서명 비밀값과 `signCommand` 를 더한다.

## 공개 전환 — 자동 업데이트 켜기

1. 레포 이력의 비밀값을 스캔하고 공개로 바꾼다. `src-tauri/licenses/THIRD-PARTY-NOTICES.md` 의 소스 요청 연락처(지금은
   `https://lemoncloud.io`)가 외부 사람에게 닿는지 확인한다. 피드 주소(`plugins.updater.endpoints`)는
   레포 `lemoncloud-io/doki-app` 의 `releases/latest/download/latest.json` 이다 — 레포 이름은 2026-12-08 에
   `2nd-brain-app` 에서 `doki-app` 으로 바꿨다(GitHub 이 옛 주소를 새 주소로 넘겨 준다).
   설치 경로·앱 데이터 폴더는 레포 이름과 무관하다(Tauri 판은 `%LOCALAPPDATA%\Doki`·번들 id `io.lemoncloud.doki` 아래).
2. 앱에 `tauri-plugin-updater` 를 넣고 시작 30초 뒤·6시간마다 확인하는 흐름과 설정 → 앱 업데이트 화면을 Tauri 판으로 옮긴다.
3. Windows 서명을 먼저 붙인다 — 서명 없는 설치 파일을 앱이 스스로 받아 실행하게 두지 않는다.
4. 새 버전을 태그로 내고 draft 를 **공개**한다.

## 언인스톨

언인스톨러 둘과 삭제 경로 정본은 `build/` 에 있다(절차·매트릭스 = `docs/INSTALL-TEST.md`).

- **mac** — `build/uninstall-mac.command` 를 `src-tauri/tauri.macos.conf.json` 이 `Doki.app/Contents/Resources/Uninstall Doki.command`
  로 싣는다. `bash "/Applications/Doki.app/Contents/Resources/Uninstall Doki.command"` 로 부르면 앱·앱 데이터(`io.lemoncloud.doki`)와
  앱이 깐 CLI(마커가 있는 것만)를 지운다. dmg 창에는 따로 두지 않는다(Tauri dmg 설정에 파일을 더할 자리가 없다).
- **Windows** — `build/installer.nsh` 를 `tauri.conf.json` `bundle.windows.nsis.installerHooks` 가 Tauri NSIS 템플릿에 끼운다.
  설치 폴더와 앱 데이터(사람이 "앱 데이터 지우기" 를 고를 때)는 템플릿이 지우고, 훅은 앱이 깐 CLI 를 한 번 물어 지운다. 업데이트(`/UPDATE`)에서는 아무것도 안 한다.
- 정본 `build/uninstall-targets.json` 과 두 언인스톨러는 `src-tauri/tests/uninstall.rs` 가 대조한다. 실제 설치본 언인스톨 스모크는 아직 없다.
