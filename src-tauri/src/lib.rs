//! Doki Tauri 셸 — 렌더러 웹 빌드(`dist-web/`, dev 는 `pnpm dev:web`)를 창 하나에 띄운다.
//! 도메인 명령은 슬라이스마다 `src/commands/<domain>.rs` 에 얇게 붙는다(플랜 Boundaries). ui-hangul-ignore: 주석

pub fn run() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("failed to run the Doki app");
}
