//! 노트 판정의 순수 함수 — 디스크·git 없이 문자열·목록만 본다(Electron 판 `note-run-pure.ts`).

use std::collections::BTreeMap;

use sha2::{Digest, Sha256};

pub fn sha256(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `-z` porcelain — "XY path\0" 줄. 이름 바꾸기는 끈 채로 부른다
pub fn parse_status(out: &str) -> BTreeMap<String, String> {
    out.split('\0')
        .filter(|line| line.len() > 3 && line.is_char_boundary(3))
        .map(|line| (line[3..].to_string(), line[..2].to_string()))
        .collect()
}

pub fn untracked_code(code: &str) -> bool {
    code == "??" || code == "!!"
}

/// 중첩 저장소처럼 git 이 폴더째 알리는 항목 — 파일 단위로 판정하지 않는다
pub fn is_dir_entry(rel: &str) -> bool {
    rel.ends_with('/')
}

pub fn is_ignore_file(rel: &str) -> bool {
    rel.rsplit('/').next() == Some(".gitignore")
}

/// 커밋 제목의 이름 — 볼트에 남는 기록이라 화면 언어를 따르지 않는다(D8)
// ui-hangul-ignore: 볼트 커밋 메시지(D8)
pub fn slug_of(rels: &[String]) -> String {
    let first = rels.first().map_or("note", String::as_str);
    let name = first.rsplit('/').next().unwrap_or(first);
    let stem = if name.to_lowercase().ends_with(".md") {
        &name[..name.len() - 3]
    } else {
        name
    };
    if rels.len() > 1 {
        format!("{stem} 외 {}", rels.len() - 1)
    } else {
        stem.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn porcelain_entries_become_path_to_code() {
        let parsed = parse_status("?? private/a.md\0 M outputs/p.md\0!! private/\0\0x");
        assert_eq!(parsed.get("private/a.md").map(String::as_str), Some("??"));
        assert_eq!(parsed.get("outputs/p.md").map(String::as_str), Some(" M"));
        assert_eq!(parsed.get("private/").map(String::as_str), Some("!!"));
        assert_eq!(parsed.len(), 3);
    }

    #[test]
    fn slugs_name_the_first_file_and_count_the_rest() {
        assert_eq!(slug_of(&["private/오늘.md".into()]), "오늘");
        assert_eq!(
            slug_of(&["a/b.MD".into(), "c.md".into(), "d.md".into()]),
            "b 외 2"
        );
        assert_eq!(slug_of(&[]), "note");
        assert_eq!(slug_of(&["x/data.csv".into()]), "data.csv");
    }

    #[test]
    fn status_predicates_and_a_known_hash() {
        assert!(untracked_code("??") && untracked_code("!!") && !untracked_code(" M"));
        assert!(is_dir_entry("nested/") && !is_dir_entry("a.md"));
        assert!(is_ignore_file("private/.gitignore") && is_ignore_file(".gitignore"));
        assert!(!is_ignore_file("a.gitignore"));
        assert_eq!(
            sha256(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
