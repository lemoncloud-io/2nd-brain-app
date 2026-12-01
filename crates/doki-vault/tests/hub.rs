//! 폴더 허브 링크 — doki 템플릿의 `outputs/README.md` 모양 그대로 이어 단다

use std::fs;

use doki_vault::link_from_hub;

const HUB: &str = "# outputs/\n\n설명.\n\n## Document Map\n\n> 목록이다.\n\n- [Lint](2026-08-28-vault-lint.md)\n- [Ingest 2026-10-19](runs/2026-10-19-ingest-steve-lemon.md)\n";

fn vault_with(hub: Option<&str>) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("outputs")).unwrap();
    if let Some(text) = hub {
        fs::write(tmp.path().join("outputs/README.md"), text).unwrap();
    }
    tmp
}

fn hub(dir: &tempfile::TempDir) -> String {
    fs::read_to_string(dir.path().join("outputs/README.md")).unwrap()
}

#[test]
fn a_new_document_goes_last_in_the_document_map() {
    let v = vault_with(Some(HUB));
    assert!(
        link_from_hub(
            v.path(),
            "outputs/README.md",
            "Ingest 2026-12-01",
            "runs/2026-12-01-ingest-tak.md"
        )
        .unwrap()
    );
    assert_eq!(
        hub(&v),
        format!("{HUB}- [Ingest 2026-12-01](runs/2026-12-01-ingest-tak.md)\n")
    );
}

#[test]
fn the_same_target_is_not_linked_twice() {
    let v = vault_with(Some(HUB));
    assert!(
        !link_from_hub(
            v.path(),
            "outputs/README.md",
            "다른 제목",
            "runs/2026-10-19-ingest-steve-lemon.md"
        )
        .unwrap()
    );
    assert_eq!(hub(&v), HUB);
}

#[test]
fn a_later_section_stays_after_the_new_line() {
    let v = vault_with(Some(
        "# outputs/\n\n## Document Map\n\n- [A](a.md)\n\n## Notes\n\n본문\n",
    ));
    link_from_hub(v.path(), "outputs/README.md", "B [초안]", "b.md").unwrap();
    assert_eq!(
        hub(&v),
        "# outputs/\n\n## Document Map\n\n- [A](a.md)\n- [B \\[초안\\]](b.md)\n\n## Notes\n\n본문\n"
    );
}

#[test]
fn a_hub_without_the_section_gains_it_at_the_end() {
    let v = vault_with(Some("# outputs/\n\n설명.\n"));
    link_from_hub(v.path(), "outputs/README.md", "A", "a.md").unwrap();
    assert_eq!(
        hub(&v),
        "# outputs/\n\n설명.\n\n## Document Map\n\n- [A](a.md)\n"
    );
}

#[test]
fn no_hub_means_no_change() {
    let v = vault_with(None);
    assert!(!link_from_hub(v.path(), "outputs/README.md", "A", "a.md").unwrap());
    assert!(!v.path().join("outputs/README.md").exists());
}
