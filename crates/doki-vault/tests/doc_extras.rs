//! 문서 곁기능 — 북마크·첨부·템플릿. Electron 판 `bookmarks.test.ts`·`attachments.test.ts`·`note-templates.test.ts` 의
//! 사례를 그대로 옮긴다(AC-44). 문장은 만들지 않는다 — 실패는 종류로. ui-hangul-ignore: 테스트 주석

use std::fs;
use std::path::Path;

use doki_vault::{
    ATTACHMENT_MAX_BYTES, DocExtraError, list_bookmarks, list_templates, save_attachment,
    toggle_bookmark,
};
use serde_json::{Value, json};

const PNG: [u8; 4] = [137, 80, 78, 71];
const STAMP: &str = "20260922090507";

fn vault(bookmarks: Option<Value>) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    if let Some(json) = bookmarks {
        fs::create_dir(tmp.path().join(".obsidian")).unwrap();
        fs::write(
            tmp.path().join(".obsidian/bookmarks.json"),
            json.to_string(),
        )
        .unwrap();
    }
    tmp
}

fn saved(dir: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(dir.join(".obsidian/bookmarks.json")).unwrap())
        .unwrap()
}

#[test]
fn bookmarks_start_empty_and_are_made_in_the_obsidian_shape() {
    let tmp = vault(None);
    let d = tmp.path();
    assert!(list_bookmarks(d).is_empty());
    assert_eq!(
        toggle_bookmark(d, "wiki/a.md", 1).unwrap(),
        vec!["wiki/a.md"]
    );
    assert_eq!(
        saved(d),
        json!({ "items": [{ "type": "file", "ctime": 1, "path": "wiki/a.md" }] })
    );
    // 끝에 줄바꿈 하나, 들여쓰기 2칸 — Obsidian 이 쓰는 모양
    let text = fs::read_to_string(d.join(".obsidian/bookmarks.json")).unwrap();
    assert!(
        text.ends_with("}\n") && text.contains("\n  \"items\""),
        "{text}"
    );
}

#[test]
fn other_items_stay_and_files_inside_groups_are_read_and_dropped() {
    let tmp = vault(Some(json!({
        "items": [
            { "type": "search", "query": "x" },
            { "type": "group", "title": "g", "items": [{ "type": "file", "path": "wiki/in.md" }] },
            { "type": "file", "path": "wiki/top.md" }
        ]
    })));
    let d = tmp.path();
    assert_eq!(list_bookmarks(d), vec!["wiki/in.md", "wiki/top.md"]);
    assert_eq!(
        toggle_bookmark(d, "wiki/in.md", 5).unwrap(),
        vec!["wiki/top.md"]
    );
    let after = saved(d);
    assert_eq!(after["items"][0], json!({ "type": "search", "query": "x" }));
    assert_eq!(
        after["items"][1],
        json!({ "type": "group", "title": "g", "items": [] })
    );
}

#[test]
fn unknown_top_level_keys_and_their_order_survive_a_toggle() {
    let tmp = vault(Some(
        json!({ "items": [], "zeta": 1, "alpha": { "k": true } }),
    ));
    let d = tmp.path();
    toggle_bookmark(d, "wiki/a.md", 7).unwrap();
    let text = fs::read_to_string(d.join(".obsidian/bookmarks.json")).unwrap();
    assert!(
        text.find("\"zeta\"").unwrap() < text.find("\"alpha\"").unwrap(),
        "{text}"
    );
    assert_eq!(saved(d)["alpha"], json!({ "k": true }));
}

#[test]
fn a_second_toggle_removes_what_the_first_added() {
    let tmp = vault(None);
    let d = tmp.path();
    toggle_bookmark(d, "wiki/a.md", 1).unwrap();
    toggle_bookmark(d, "wiki/b.md", 2).unwrap();
    assert_eq!(
        toggle_bookmark(d, "wiki/a.md", 3).unwrap(),
        vec!["wiki/b.md"]
    );
}

#[test]
fn a_broken_bookmarks_file_is_never_overwritten() {
    let tmp = vault(None);
    let d = tmp.path();
    fs::create_dir(d.join(".obsidian")).unwrap();
    fs::write(d.join(".obsidian/bookmarks.json"), "{ 깨짐").unwrap();
    assert!(list_bookmarks(d).is_empty());
    assert_eq!(
        toggle_bookmark(d, "wiki/a.md", 1),
        Err(DocExtraError::BookmarksUnreadable)
    );
    assert_eq!(
        fs::read_to_string(d.join(".obsidian/bookmarks.json")).unwrap(),
        "{ 깨짐"
    );
    // items 배열이 없는 JSON 도 Obsidian 파일이 아니다
    fs::write(d.join(".obsidian/bookmarks.json"), "{}").unwrap();
    assert_eq!(
        toggle_bookmark(d, "wiki/a.md", 1),
        Err(DocExtraError::BookmarksUnreadable)
    );
}

#[cfg(unix)]
#[test]
fn an_obsidian_folder_linked_outside_the_vault_is_neither_read_nor_written() {
    let tmp = vault(None);
    let outside = tempfile::tempdir().unwrap();
    fs::write(
        outside.path().join("bookmarks.json"),
        json!({ "items": [{ "type": "file", "path": "wiki/a.md" }] }).to_string(),
    )
    .unwrap();
    std::os::unix::fs::symlink(outside.path(), tmp.path().join(".obsidian")).unwrap();
    assert!(list_bookmarks(tmp.path()).is_empty());
    assert_eq!(
        toggle_bookmark(tmp.path(), "wiki/b.md", 1),
        Err(DocExtraError::BookmarksUnreadable)
    );
    let left: Value =
        serde_json::from_str(&fs::read_to_string(outside.path().join("bookmarks.json")).unwrap())
            .unwrap();
    assert_eq!(left["items"].as_array().unwrap().len(), 1);
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 1);
}

#[test]
fn only_vault_documents_can_be_bookmarked() {
    let tmp = vault(None);
    let d = tmp.path();
    for rel in [
        "../x.md",
        ".git/config",
        ".obsidian/app.json",
        "wiki/.hidden/a.md",
    ] {
        assert_eq!(
            toggle_bookmark(d, rel, 1),
            Err(DocExtraError::BookmarkOnlyVault),
            "{rel}"
        );
    }
    assert!(!d.join(".obsidian/bookmarks.json").exists());
}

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
