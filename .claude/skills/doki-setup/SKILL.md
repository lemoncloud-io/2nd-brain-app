---
name: doki-setup
description: Doki 개발 PC 를 처음 준비하거나 준비 상태를 점검한다 — 도구 판·의존성·번들 git·웹 빌드를 확인하고 빠진 것만 채운다. "개발 환경 세팅", "처음 받았다", "pnpm dev 가 안 뜬다", "cargo test 가 git 을 못 찾는다" 같은 요청에.
---

# Doki 개발 환경 준비

요구 판의 정본은 `CONTRIBUTING.md § Setup`(Node 22·pnpm 10)과 `rust-toolchain.toml`(Rust 판·rustfmt·clippy)이다.
여기 숫자를 따로 적지 않는다 — 어긋나면 그 두 파일을 따른다.

## 1. 점검 (읽기만)

아래를 한 번에 돌려 표로 보고한다. 이 단계에서는 아무것도 설치하지 않는다.

```sh
node -v; pnpm -v; rustup show active-toolchain; cargo -V
python3 -c 'import yaml; print("pyyaml ok")'      # cargo test --workspace 의 vault_kit_parity 가 없으면 실패한다
ls src-tauri/resources/git >/dev/null 2>&1 && echo 'bundled git ok' || echo 'bundled git missing'
ls dist-web/index.html >/dev/null 2>&1 && echo 'dist-web ok' || echo 'dist-web missing'
ls node_modules/.modules.yaml >/dev/null 2>&1 && echo 'node_modules ok' || echo 'node_modules missing'
```

플랫폼별로 더 본다.

- macOS: `xcode-select -p`(Xcode Command Line Tools). 웹 e2e 는 설치된 Google Chrome 을 쓴다(`/Applications/Google Chrome.app`).
- Windows: Visual Studio Build Tools(C++ 워크로드)·WebView2. Rust 가짜 CLI 테스트는 unix 전용이라 Windows 에서는 건너뛴다(`#![cfg(unix)]`).

## 2. 빠진 것 채우기

사용자에게 무엇을 설치할지 한 번 보여 주고 동의를 받은 뒤 순서대로 한다. 시스템 전역 설치(Node·rustup·Xcode CLT)는
직접 하지 말고 명령만 안내한다 — 레포 안의 일만 직접 돌린다.

1. `pnpm install` — `node_modules` 가 없거나 `pnpm-lock.yaml` 이 바뀌었을 때.
2. `node scripts/fetch-git.mjs` — 번들 git(`src-tauri/resources/git`, 커밋하지 않는다). Rust 테스트·`pnpm dev` 전에 필요하다.
3. `pnpm build:web` — `tauri::generate_context!` 가 `dist-web/` 를 싣는다. `cargo build`·`cargo test` 전에 한 번.
4. `python3 -m pip install pyyaml` — `crates/doki-verify/tests/vault_kit_parity.rs` 가 쓴다. 없으면 건너뛰지 않고 실패해 `cargo test --workspace` 가 빨개진다.

## 3. 확인

```sh
pnpm typecheck && pnpm test
cargo test -p doki-wiki    # Rust 가 도는지 가장 빨리 보는 크레이트
python3 -c 'import yaml'   # 전체 Rust 테스트 전제
```

둘 다 초록이면 "준비됨" 으로 보고하고, `pnpm dev` 로 앱을 띄울 수 있다고 알린다.
실패하면 실패한 명령과 마지막 오류 줄을 그대로 보이고 1단계 표에서 빠진 항목과 잇는다.

## 자주 걸리는 것

- `cargo build` 가 `dist-web` 이 없다고 멈춘다 → 2-3.
- `doki-git` 테스트가 git 실행 파일을 못 찾는다 → 2-2.
- `ipc_launch.rs` 가 `doki-mcp` 를 못 찾는다 → `cargo build -p doki-mcp` 먼저.
- worktree 에서 일할 때 `node_modules` 를 심링크하지 않는다 — pnpm 이 원본 체크아웃의 링크를 바꿔 원본이 깨진다. worktree 에서 `pnpm install --frozen-lockfile`.
  Rust `target/` 도 worktree 마다 따로 둔다.
