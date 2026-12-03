//! 답이 실제로 기댄 문서 — 앱이 실은 문서 중 답이 경로로 인용한 것만 고른다(Electron 판 `cited-refs.ts`).
//! ui-hangul-ignore: 개발자 주석

use unicode_normalization::UnicodeNormalization;

/// 경로에 이어 붙을 수 있는 글자 — 앞뒤가 이것이면 더 긴 다른 경로의 일부다
fn path_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '@' | '.' | '-' | '/')
}

fn cites_at(text: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let mut from = 0;
    while let Some(pos) = text[from..].find(needle) {
        let at = from + pos;
        let before = text[..at].chars().next_back();
        let after = text[at + needle.len()..].chars().next();
        if !before.is_some_and(path_char) && !after.is_some_and(path_char) {
            return true;
        }
        from = at + text[at..].chars().next().map_or(1, char::len_utf8);
    }
    false
}

/// `candidates` 중 `text` 가 보관함 상대경로로 적은 것, candidates 순서대로. 양쪽을 NFC 로 접어 비교하고 `.md` 를 뗀 꼴도 인용이다
pub fn cited_rels(text: &str, candidates: &[String]) -> Vec<String> {
    let body: String = text.nfc().collect();
    candidates
        .iter()
        .filter(|rel| {
            let path: String = rel.nfc().collect();
            cites_at(&body, &path)
                || path
                    .strip_suffix(".md")
                    .is_some_and(|bare| cites_at(&body, bare))
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn only_cited_candidates_in_candidate_order() {
        let candidates = owned(&[
            "wiki/apple.md",
            "projects/@lemoncloud-io/hello/README.md",
            "wiki/b.md",
        ]);
        let text = "근거: `projects/@lemoncloud-io/hello/README.md` 와 `wiki/apple.md`.";
        assert_eq!(
            cited_rels(text, &candidates),
            owned(&["wiki/apple.md", "projects/@lemoncloud-io/hello/README.md"])
        );
        assert!(cited_rels("Hello. 무엇을 도와줄까?", &candidates).is_empty());
        assert!(cited_rels("`wiki/apple.md.bak` · `old/wiki/b.md`", &candidates).is_empty());
        assert_eq!(
            cited_rels("wiki/apple 을 보라", &candidates),
            owned(&["wiki/apple.md"])
        );
    }

    #[test]
    fn decomposed_hangul_names_match_composed_citations() {
        let nfd: String = "wiki/사과.md".nfd().collect();
        assert_eq!(
            cited_rels("`wiki/사과.md`", std::slice::from_ref(&nfd)),
            vec![nfd.clone()]
        );
    }
}
