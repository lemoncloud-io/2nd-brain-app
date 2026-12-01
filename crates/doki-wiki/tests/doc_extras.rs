//! 체크박스 수 — Electron 판 `checkbox.test.ts`·`wiki-service.test.ts`(checkboxCounts)
//! 의 사례를 옮긴다(AC-44). ui-hangul-ignore: 테스트 주석

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use doki_wiki::{CHECKBOX_BATCH, CheckboxCount, checkbox_counts, count_checkboxes};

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
    assert_eq!(count_checkboxes("- [ ]\n"), count(0, 1));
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
