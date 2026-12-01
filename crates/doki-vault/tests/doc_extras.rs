//! 문서 곁기능 — 첨부·템플릿. Electron 판 `attachments.test.ts`·`note-templates.test.ts` 의
//! 사례를 그대로 옮긴다(AC-44). 문장은 만들지 않는다 — 실패는 종류로. ui-hangul-ignore: 테스트 주석

use std::fs;

use doki_vault::{ATTACHMENT_MAX_BYTES, DocExtraError, list_templates, save_attachment};

const PNG: [u8; 4] = [137, 80, 78, 71];
const STAMP: &str = "20260922090507";

#[test]
fn a_pasted_image_is_named_by_the_time_it_was_pasted() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let rel = save_attachment(d, "image.png", &PNG, STAMP).unwrap();
    assert_eq!(rel, "attachments/Pasted image 20260922090507.png");
    assert_eq!(fs::read(d.join(&rel)).unwrap(), PNG);
    // 이름이 비었으면 확장자를 몰라 png — 같은 이름이 있으니 번호가 붙는다
    assert_eq!(
        save_attachment(d, "", &PNG, STAMP).unwrap(),
        "attachments/Pasted image 20260922090507 1.png"
    );
    // 클립보드 이름은 대소문자를 가리지 않고, 확장자는 소문자로 쓴다
    assert_eq!(
        save_attachment(d, "IMAGE.JPG", &PNG, STAMP).unwrap(),
        "attachments/Pasted image 20260922090507.jpg"
    );
}

#[test]
fn a_taken_name_gets_a_number_and_is_never_overwritten() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    assert_eq!(
        save_attachment(d, "도식.png", &PNG, STAMP).unwrap(),
        "attachments/도식.png"
    );
    assert_eq!(
        save_attachment(d, "도식.png", &[1], STAMP).unwrap(),
        "attachments/도식 1.png"
    );
    assert_eq!(fs::read(d.join("attachments/도식.png")).unwrap(), PNG);
}

#[test]
fn path_pieces_and_link_syntax_are_stripped_from_the_name() {
    let tmp = tempfile::tempdir().unwrap();
    let rel = save_attachment(tmp.path(), "../../a[b]|c.png", &PNG, STAMP).unwrap();
    let name = rel.strip_prefix("attachments/").unwrap();
    assert!(!name.contains(['/', '[', ']', '|']), "{name}");
    // 글자만 공백으로 바뀌고 이어진 공백은 하나로 접힌다 — 점 둘은 그냥 이름 글자다
    assert_eq!(name, ".. .. a b c.png");
    assert!(tmp.path().join(&rel).is_file());
}

#[test]
fn empty_and_oversized_attachments_are_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    assert_eq!(
        save_attachment(d, "a.png", &[], STAMP),
        Err(DocExtraError::AttachEmpty)
    );
    let big = vec![0u8; ATTACHMENT_MAX_BYTES + 1];
    assert_eq!(
        save_attachment(d, "a.png", &big, STAMP),
        Err(DocExtraError::AttachTooBig)
    );
    assert!(
        !d.join("attachments").exists(),
        "nothing written on refusal"
    );
    // 상한 그대로는 받는다
    let at_limit = vec![0u8; ATTACHMENT_MAX_BYTES];
    assert!(save_attachment(d, "a.png", &at_limit, STAMP).is_ok());
}

#[test]
fn templates_are_the_markdown_directly_under_templates_in_name_order() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::create_dir_all(d.join("templates/sub")).unwrap();
    for name in ["회의.md", "daily.md", "a.png", "sub/x.md", "Weekly.MD"] {
        fs::write(d.join("templates").join(name), "").unwrap();
    }
    let list = list_templates(d, |a, b| a.to_lowercase().cmp(&b.to_lowercase()));
    let got: Vec<(&str, &str)> = list
        .iter()
        .map(|t| (t.rel.as_str(), t.name.as_str()))
        .collect();
    assert_eq!(
        got,
        vec![
            ("templates/daily.md", "daily"),
            ("templates/Weekly.MD", "Weekly"),
            ("templates/회의.md", "회의"),
        ]
    );
}

#[test]
fn a_vault_without_a_templates_folder_lists_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(list_templates(tmp.path(), |a, b| a.cmp(b)).is_empty());
}
