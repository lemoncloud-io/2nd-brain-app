//! 커밋된 TS 바인딩이 지금 Rust 명령과 같은가 — `pnpm check:bindings`(AC-8).
//! 생성이 실패하면 "최신" 이 아니라 실패다. ui-hangul-ignore: 테스트 주석

#[test]
fn committed_bindings_match_the_rust_commands() {
    let dir = tempfile::tempdir().unwrap();
    let fresh = dir.path().join("bindings.ts");
    doki_lib::export_bindings(&fresh).expect("bindings export failed");
    let generated = std::fs::read_to_string(&fresh).expect("export wrote no file");
    assert!(
        generated.contains("export const commands"),
        "generated bindings have no commands:\n{generated}"
    );

    let committed_path = doki_lib::bindings_path();
    let committed = std::fs::read_to_string(&committed_path).unwrap_or_default();
    // Windows 체크아웃의 CRLF 는 차이로 치지 않는다
    let committed = committed.replace("\r\n", "\n");
    assert!(
        committed == generated,
        "{} is stale — run `pnpm gen:bindings` and commit it",
        committed_path.display()
    );
}
