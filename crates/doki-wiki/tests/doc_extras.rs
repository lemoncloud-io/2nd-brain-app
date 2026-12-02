//! 체크박스 수·`.base` 입력 — Electron 판 `checkbox.test.ts`·`wiki-service.test.ts`(checkboxCounts)·`base-service.test.ts`
//! 의 사례를 옮긴다(AC-44). ui-hangul-ignore: 테스트 주석

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use doki_vault::DocExtraError;
use doki_wiki::{
    CHECKBOX_BATCH, CheckboxCount, PageCache, base_source, checkbox_counts, count_checkboxes,
};
use serde_json::json;

fn count(done: u32, total: u32) -> CheckboxCount {
    CheckboxCount { done, total }
}

#[test]
fn checkboxes_inside_code_fences_are_not_counted() {
    assert_eq!(
        count_checkboxes("```\n- [ ] 코드\n```\n\n- [ ] 진짜\n"),
        count(0, 1)
    );
    // ~~~ 로 연 것은 ~~~ 로 닫고, 다른 문자로는 닫히지 않는다
    assert_eq!(
        count_checkboxes("~~~\n- [x] a\n~~~\n- [ ] b\n"),
        count(0, 1)
    );
    assert_eq!(
        count_checkboxes("```\n- [x] a\n~~~\n- [x] b\n```\n- [ ] z\n"),
        count(0, 1)
    );
}

#[test]
fn x_and_capital_x_are_done_and_numbered_lists_count_too() {
    assert_eq!(count_checkboxes("- [x] a\n- [X] b\n- [ ] c\n"), count(2, 3));
    assert_eq!(count_checkboxes("1. [ ] 첫째\n2) [x] 둘째\n"), count(1, 2));
    assert_eq!(count_checkboxes("  * [ ] 들여쓴\n"), count(0, 1));
}

#[test]
fn a_bracket_without_a_space_after_it_is_not_a_checkbox() {
    assert_eq!(count_checkboxes("- [ ]x\n"), count(0, 0));
    // 빈 체크박스는 리더가 글자 그대로 그린다 — 세지 않는다
    assert_eq!(count_checkboxes("- [ ]\n"), count(0, 0));
    assert_eq!(count_checkboxes("- [ ]  \n- [x]\n"), count(0, 0));
    assert_eq!(count_checkboxes("# 제목\n\n그냥 글\n"), count(0, 0));
}

fn seed_private(dir: &Path) {
    fs::create_dir_all(dir.join("private")).unwrap();
    fs::write(dir.join("private/plan.md"), "# 계획\n- [x] 가\n- [ ] 나\n").unwrap();
    fs::write(dir.join("private/memo.md"), "# 메모\n그냥 글\n").unwrap();
}

#[test]
fn only_markdown_with_checkboxes_come_back_and_bad_paths_drop_out() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed_private(d);
    fs::write(d.join("private/a.txt"), "- [ ] 글\n").unwrap();
    fs::create_dir_all(d.join(".obsidian")).unwrap();
    fs::write(d.join(".obsidian/h.md"), "- [ ] 숨김\n").unwrap();
    let rels: Vec<String> = [
        "private/plan.md",
        "private/memo.md",
        "../outside.md",
        "private/없는-파일.md",
        "private/a.txt",
        ".obsidian/h.md",
        "private/../private/plan.md",
    ]
    .map(String::from)
    .to_vec();
    let counts = checkbox_counts(d, &rels);
    assert_eq!(
        counts,
        HashMap::from([
            ("private/plan.md".to_string(), count(1, 2)),
            // 접어서 같은 파일이 되는 경로는 물은 그대로의 이름으로 답한다
            ("private/../private/plan.md".to_string(), count(1, 2)),
        ])
    );
    assert!(checkbox_counts(d, &[]).is_empty());
}

#[test]
fn the_count_is_capped_per_call() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::create_dir_all(d.join("private")).unwrap();
    let rels: Vec<String> = (0..600).map(|i| format!("private/bulk-{i}.md")).collect();
    fs::write(d.join("private/bulk-0.md"), "- [ ] 가\n").unwrap();
    fs::write(d.join("private/bulk-599.md"), "- [ ] 나\n").unwrap();
    let counts = checkbox_counts(d, &rels);
    assert_eq!(counts.get("private/bulk-0.md"), Some(&count(0, 1)));
    assert!(!counts.contains_key("private/bulk-599.md"));
    assert_eq!(CHECKBOX_BATCH, 400);
}

fn note(vault: &Path, rel: &str, frontmatter: &str) {
    let full = vault.join(rel);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    fs::write(full, format!("---\n{frontmatter}\n---\n\n# {rel}\n")).unwrap();
}

fn base_vault() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    note(
        d,
        "projects/hermes/README.md",
        "type: project\nstatus: active",
    );
    note(d, "wiki/생각.md", "type: idea\ntags: [a, b]");
    fs::create_dir_all(d.join("raw")).unwrap();
    fs::write(d.join("raw/원본.md"), "# 그냥 글\n").unwrap();
    fs::write(
        d.join("meet.md"),
        "---\ntype: note\n---\n\n# 모임\n\n매주 #회의 에서 정한다.\n",
    )
    .unwrap();
    fs::write(d.join("projects.base"), "views:\n  - type: table\n").unwrap();
    fs::write(d.join("note.txt"), "x").unwrap();
    tmp
}

#[test]
fn a_base_comes_with_every_markdown_note_in_path_order() {
    let tmp = base_vault();
    let src = base_source(&PageCache::default(), tmp.path(), "projects.base").unwrap();
    assert_eq!(src.text, "views:\n  - type: table\n");
    assert_eq!(src.truncated, None);
    let rels: Vec<&str> = src.notes.iter().map(|n| n.rel.as_str()).collect();
    assert_eq!(
        rels,
        vec![
            "meet.md",
            "projects/hermes/README.md",
            "raw/원본.md",
            "wiki/생각.md"
        ]
    );
    let hermes = &src.notes[1];
    assert_eq!(hermes.basename, "README");
    assert_eq!(hermes.folder, "projects/hermes");
    assert_eq!(hermes.props["status"], json!("active"));
    assert_eq!(hermes.props["tags"], json!([]));
    // 노트 맨 위(폴더 없음)와 속성이 없는 문서도 들어온다 — 빈 속성으로
    assert_eq!(src.notes[0].folder, "");
    assert_eq!(src.notes[2].props.len(), 1, "only the tags key");
    assert!(src.notes[0].size > 0.0 && src.notes[0].mtime_ms > 0.0);
}

#[test]
fn tags_are_the_union_of_properties_and_inline_tags() {
    let tmp = base_vault();
    let src = base_source(&PageCache::default(), tmp.path(), "projects.base").unwrap();
    let by_rel = |rel: &str| src.notes.iter().find(|n| n.rel == rel).unwrap();
    assert_eq!(by_rel("meet.md").props["tags"], json!(["회의"]));
    assert_eq!(by_rel("wiki/생각.md").props["tags"], json!(["a", "b"]));
}

#[test]
fn a_changed_note_is_read_again() {
    let tmp = base_vault();
    let cache = PageCache::default();
    let before = base_source(&cache, tmp.path(), "projects.base").unwrap();
    assert_eq!(
        before.notes[1].props["status"],
        json!("active"),
        "{:?}",
        before.notes[1]
    );
    note(
        tmp.path(),
        "projects/hermes/README.md",
        "type: project\nstatus: done-for-good",
    );
    let after = base_source(&cache, tmp.path(), "projects.base").unwrap();
    assert_eq!(after.notes[1].props["status"], json!("done-for-good"));
}

#[test]
fn not_a_base_outside_the_vault_and_missing_are_told_apart() {
    let tmp = base_vault();
    let cache = PageCache::default();
    let d = tmp.path();
    for rel in ["wiki/생각.md", "../secrets.base", "note.txt", ""] {
        assert_eq!(
            base_source(&cache, d, rel),
            Err(DocExtraError::BaseInvalid),
            "{rel}"
        );
    }
    assert_eq!(
        base_source(&cache, d, "없다.base"),
        Err(DocExtraError::BaseMissing)
    );
}
