//! 보관함이 선언한 로컬 도구(뷰어 서버 등)를 Doki 가 여는 데 필요한 것 — 창·대화상자를 모른다.
//! 등록부 읽기·실행 전 검사(`registry`), 확인을 묶는 지문의 저장(`trust`), 자식 띄우기·포트 대기(`run`), doki-mcp ↔ Doki 요청 통로(`socket`). 확인 화면·이벤트는 `src-tauri` 의 `launcher` 가 맡는다.
//! ui-hangul-ignore: 개발자 주석

pub mod registry;
#[cfg(feature = "run")]
pub mod run;
pub mod socket;
pub mod trust;

pub use registry::{
    Launcher, Prepared, Problem, REGISTRY_PATH, Run, ToolApp, fingerprint, is_local_url, load,
    prepare,
};
