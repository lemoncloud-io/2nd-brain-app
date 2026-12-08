//! 보관함 MCP 서버 — 열린 보관함을 Claude 가 읽는 도구(검색·문서 읽기·역링크·목록)로 내놓는다(플랜 s30).
//! 보관함을 쓰는 도구는 없고, 경로는 모두 `resolve_in_vault` 를 거친다(`..`·절대 경로·심링크 탈출·`.git` 거절).
//! 보관함이 `run` 을 선언한 도구가 있으면 `launch` 가 더해진다 — 요청만 Doki 소켓으로 넘기고 실행은 Doki 의 확인 뒤다.
//! 등록(Claude Code CLI·Claude 데스크톱 설정)은 `register`.
//! ui-hangul-ignore: 개발자 주석

pub mod register;
mod server;

pub use server::{MAX_READ_BYTES, VaultServer};
