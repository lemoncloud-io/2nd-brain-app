//! 파일 트리 편집 — Electron 판 `tree-actions.test.ts` 의 사례를 그대로 옮긴다(AC-43).
//! 기본 이름은 사전 값이라 인자로 받는다. ui-hangul-ignore: 테스트 주석

use std::fs;
use std::path::Path;

use doki_vault::{
    TreeEditError, create_folder, create_note, movable_entry, move_entry, rename_entry,
};

const UNTITLED: &str = "제목 없음";
const NEW_FOLDER: &str = "새 폴더";

fn note(dir: &Path, folder: &str, typed: Option<&str>) -> Result<String, TreeEditError> {
    create_note(dir, folder, typed, UNTITLED)
}

fn folder(dir: &Path, parent: &str, typed: Option<&str>) -> Result<String, TreeEditError> {
    create_folder(dir, parent, typed, NEW_FOLDER)
}

fn seed(dir: &Path) {
    fs::create_dir_all(dir.join("private/old")).unwrap();
    fs::create_dir_all(dir.join("raw")).unwrap();
    fs::write(dir.join("private/plan.md"), "# 계획\n").unwrap();
    fs::write(dir.join("raw/src.md"), "원본").unwrap();
    fs::write(dir.join("VAULT_RULES.md"), "규칙").unwrap();
}

#[test]
fn create_note_numbers_default_names_in_the_chosen_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::create_dir(d.join("private")).unwrap();
    assert_eq!(note(d, "private", None).unwrap(), "private/제목 없음.md");
    assert_eq!(note(d, "private", None).unwrap(), "private/제목 없음 2.md");
    assert_eq!(
        fs::read_to_string(d.join("private/제목 없음.md")).unwrap(),
        ""
    );
}

#[test]
fn create_note_without_folder_goes_to_the_top() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(note(tmp.path(), "", None).unwrap(), "제목 없음.md");
}

#[test]
fn create_note_refuses_outside_hidden_and_missing_folders() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::create_dir(d.join(".obsidian")).unwrap();
    assert_eq!(note(d, "../x", None), Err(TreeEditError::NoNoteHere));
    assert_eq!(note(d, ".obsidian", None), Err(TreeEditError::NoNoteHere));
    assert_eq!(note(d, "nope", None), Err(TreeEditError::NoNoteHere));
    assert!(!d.join("../x").exists());
}

#[cfg(unix)]
#[test]
fn create_note_refuses_a_symlink_that_leaves_the_vault() {
    let tmp = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), tmp.path().join("link")).unwrap();
    assert_eq!(
        note(tmp.path(), "link", None),
        Err(TreeEditError::NoNoteHere)
    );
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
}

#[test]
fn create_folder_numbers_and_nests() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    assert_eq!(folder(d, "", None).unwrap(), "새 폴더");
    assert_eq!(folder(d, "", None).unwrap(), "새 폴더 2");
    assert!(d.join("새 폴더").is_dir());
    assert_eq!(folder(d, "새 폴더", None).unwrap(), "새 폴더/새 폴더");
    assert_eq!(folder(d, "nope", None), Err(TreeEditError::NoFolderHere));
}

#[test]
fn rename_keeps_extension_and_content() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    assert_eq!(
        rename_entry(d, "private/plan.md", "  주간 계획 ", false).unwrap(),
        "private/주간 계획.md"
    );
    assert_eq!(
        fs::read_to_string(d.join("private/주간 계획.md")).unwrap(),
        "# 계획\n"
    );
    assert!(!d.join("private/plan.md").exists());
}

#[test]
fn rename_a_folder() {
    let tmp = tempfile::tempdir().unwrap();
    seed(tmp.path());
    assert_eq!(
        rename_entry(tmp.path(), "private/old", "지난 것", false).unwrap(),
        "private/지난 것"
    );
}

#[test]
fn rename_refuses_taken_path_chars_hidden_and_blank_without_touching() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    fs::write(d.join("private/b.md"), "").unwrap();
    assert_eq!(
        rename_entry(d, "private/plan.md", "b", false),
        Err(TreeEditError::NameTaken {
            name: "b.md".into()
        })
    );
    for bad in ["../x", ".hidden", "   "] {
        assert_eq!(
            rename_entry(d, "private/plan.md", bad, false),
            Err(TreeEditError::NameRule)
        );
    }
    assert!(d.join("private/plan.md").exists());
}

#[test]
fn rename_allows_case_only_change() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(d.join("a.md"), "").unwrap();
    assert_eq!(rename_entry(d, "a.md", "A", false).unwrap(), "A.md");
}

#[test]
fn rename_to_the_same_name_is_a_no_op() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(d.join("a.md"), "").unwrap();
    assert_eq!(rename_entry(d, "a.md", "a", false).unwrap(), "a.md");
}

#[test]
fn rename_without_visible_extension_restores_the_old_one() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("a.md"), "").unwrap();
    assert_eq!(
        rename_entry(tmp.path(), "a.md", "회의록", false).unwrap(),
        "회의록.md"
    );
}

#[test]
fn rename_with_visible_extension_may_change_the_format() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(d.join("a.md"), "").unwrap();
    assert_eq!(rename_entry(d, "a.md", "a.html", true).unwrap(), "a.html");
    assert!(d.join("a.html").exists());
}

#[test]
fn rename_keeps_protected_places_locked_even_with_extension() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::create_dir(d.join("raw")).unwrap();
    fs::write(d.join("raw/x.md"), "").unwrap();
    fs::write(d.join("VAULT_RULES.md"), "").unwrap();
    assert_eq!(
        rename_entry(d, "raw/x.md", "x.html", true),
        Err(TreeEditError::RawLocked)
    );
    assert_eq!(
        rename_entry(d, "VAULT_RULES.md", "rules.html", true),
        Err(TreeEditError::RulesLocked)
    );
}

#[test]
fn move_returns_the_new_path() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    assert_eq!(
        move_entry(d, "private/plan.md", "private/old").unwrap(),
        "private/old/plan.md"
    );
    assert_eq!(move_entry(d, "private/old/plan.md", "").unwrap(), "plan.md");
}

#[test]
fn move_refuses_into_self_into_raw_and_taken_names() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    fs::write(d.join("private/old/plan.md"), "").unwrap();
    assert_eq!(
        move_entry(d, "private/old", "private/old"),
        Err(TreeEditError::NoMoveIntoSelf)
    );
    assert_eq!(
        move_entry(d, "private", "private/old"),
        Err(TreeEditError::TopLocked)
    );
    assert_eq!(
        move_entry(d, "private/plan.md", "raw"),
        Err(TreeEditError::NoMoveIntoRaw)
    );
    assert_eq!(
        move_entry(d, "private/plan.md", "private/old"),
        Err(TreeEditError::MoveTaken {
            name: "plan.md".into()
        })
    );
    assert_eq!(
        fs::read_to_string(d.join("private/plan.md")).unwrap(),
        "# 계획\n"
    );
}

#[test]
fn move_refuses_a_folder_into_its_own_child() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::create_dir_all(d.join("a/b/c")).unwrap();
    assert_eq!(
        move_entry(d, "a/b", "a/b/c"),
        Err(TreeEditError::NoMoveIntoSelf)
    );
    assert_eq!(
        move_entry(d, "a/b", "nope"),
        Err(TreeEditError::NoMoveThere)
    );
}

#[test]
fn movable_entry_refuses_skeleton_raw_rules_missing_and_outside() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    assert_eq!(movable_entry(d, "private"), Err(TreeEditError::TopLocked));
    assert_eq!(
        movable_entry(d, "raw/src.md"),
        Err(TreeEditError::RawLocked)
    );
    assert_eq!(
        movable_entry(d, "VAULT_RULES.md"),
        Err(TreeEditError::RulesLocked)
    );
    assert_eq!(
        movable_entry(d, "private/nope.md"),
        Err(TreeEditError::EntryMissing)
    );
    assert_eq!(movable_entry(d, "../x"), Err(TreeEditError::EntryInvalid));
    assert!(movable_entry(d, "private/plan.md").is_ok());
}

#[cfg(unix)]
#[test]
fn movable_entry_refuses_a_symlink_that_leaves_the_vault() {
    let tmp = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("f.md"), "").unwrap();
    fs::create_dir(tmp.path().join("p")).unwrap();
    std::os::unix::fs::symlink(outside.path(), tmp.path().join("p/link")).unwrap();
    assert_eq!(
        movable_entry(tmp.path(), "p/link/f.md"),
        Err(TreeEditError::EntryMissing)
    );
}

#[test]
fn create_with_a_typed_name() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    assert_eq!(note(d, "", Some("회의록")).unwrap(), "회의록.md");
    assert!(d.join("회의록.md").exists());
    assert_eq!(note(d, "", Some("메모.md")).unwrap(), "메모.md");
    assert_eq!(folder(d, "", Some("기획")).unwrap(), "기획");
    assert!(d.join("기획").is_dir());
}

#[test]
fn create_refuses_a_taken_typed_name_instead_of_numbering() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    note(d, "", Some("회의록")).unwrap();
    assert_eq!(
        note(d, "", Some("회의록")),
        Err(TreeEditError::NameTaken {
            name: "회의록.md".into()
        })
    );
    fs::create_dir(d.join("기획")).unwrap();
    assert_eq!(
        folder(d, "", Some("기획")),
        Err(TreeEditError::NameTaken {
            name: "기획".into()
        })
    );
}

#[test]
fn create_refuses_path_chars_leading_dot_and_blank() {
    let tmp = tempfile::tempdir().unwrap();
    for bad in ["a/b", ".숨김", "  ", "a:b", ".."] {
        assert_eq!(
            note(tmp.path(), "", Some(bad)),
            Err(TreeEditError::NameRule)
        );
        assert_eq!(
            folder(tmp.path(), "", Some(bad)),
            Err(TreeEditError::NameRule)
        );
    }
}

#[test]
fn create_keeps_text_formats_and_notes_everything_else() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    for keep in ["index.html", "메모.txt", "data.json"] {
        assert_eq!(note(d, "", Some(keep)).unwrap(), keep);
        assert!(d.join(keep).exists());
    }
    // 점이 든 제목·글로 채울 수 없는 형식은 노트로
    for (typed, made) in [
        ("회의 2026.09.21", "회의 2026.09.21.md"),
        ("setup.sh", "setup.sh.md"),
        ("shot.png", "shot.png.md"),
        ("clip.mp4", "clip.mp4.md"),
        ("보고.pdf", "보고.pdf.md"),
        ("view.base", "view.base.md"),
    ] {
        assert_eq!(note(d, "", Some(typed)).unwrap(), made);
    }
}

#[test]
fn folder_names_keep_their_dots() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(folder(tmp.path(), "", Some("2026.09")).unwrap(), "2026.09");
}
