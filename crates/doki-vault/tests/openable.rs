//! 기본 앱으로 열어도 되는 보관함 파일 — 종류는 링크가 아니라 실제 대상의 확장자로 본다(옛 vault-path.test.ts openableInVault).
//! ui-hangul-ignore: 테스트 주석

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::symlink;

use doki_vault::{FileKind, openable_in_vault};

const KINDS: &[FileKind] = &[FileKind::Html, FileKind::Office];

#[test]
fn html_and_word_open_but_a_docx_named_link_to_a_script_does_not() {
    let tmp = tempfile::tempdir().unwrap();
    let v = tmp.path();
    fs::create_dir(v.join("wiki")).unwrap();
    fs::write(v.join("wiki/보고.docx"), "docx").unwrap();
    fs::write(v.join("wiki/run.command"), "echo hi").unwrap();
    symlink(v.join("wiki/run.command"), v.join("wiki/가짜.docx")).unwrap();
    let real = fs::canonicalize(v).unwrap();
    assert_eq!(
        openable_in_vault(&real, "wiki/보고.docx", KINDS),
        Some(real.join("wiki/보고.docx"))
    );
    assert_eq!(openable_in_vault(&real, "wiki/가짜.docx", KINDS), None);
    assert_eq!(openable_in_vault(&real, "wiki/run.command", KINDS), None);
    assert_eq!(openable_in_vault(&real, "wiki/없음.docx", KINDS), None);
}

#[test]
fn other_kinds_and_escapes_are_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let v = tmp.path();
    fs::write(v.join("a.md"), "# a").unwrap();
    fs::write(v.join("a.html"), "<p>").unwrap();
    let real = fs::canonicalize(v).unwrap();
    assert_eq!(openable_in_vault(&real, "a.md", KINDS), None);
    assert_eq!(openable_in_vault(&real, "../a.html", KINDS), None);
    assert!(openable_in_vault(&real, "a.html", KINDS).is_some());
}
