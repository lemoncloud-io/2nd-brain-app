//! doki-wiki 단위 사례 — 대조표(search_parity)가 덮지 않는 경계: 보관함 밖 링크, 캐시 갱신, 큰 보관함 시간.
//! ui-hangul-ignore: 테스트 주석

use std::fs;
use std::time::Instant;

use doki_wiki::{
    FrontmatterError, LinkResolver, PageCache, PageRef, frontmatter_length, is_vault_doc,
    list_docs, list_wiki, parse_wiki_page, search_vault, tokenize_query,
};

#[test]
fn links_leaving_the_vault_are_never_vault_files() {
    let tmp = tempfile::tempdir().unwrap();
    let vault = tmp.path().join("v");
    fs::create_dir_all(vault.join("wiki")).unwrap();
    fs::create_dir_all(vault.join("projects")).unwrap();
    fs::write(tmp.path().join("outside.md"), "# 밖\n").unwrap();
    fs::write(vault.join("projects/in.md"), "# 안\n").unwrap();
    fs::write(
        vault.join("wiki/a.md"),
        "[[../outside]] [[projects/in]] [[nowhere]]\n",
    )
    .unwrap();
    let pages = list_wiki(&PageCache::default(), &vault).unwrap();
    let marks: Vec<(&str, Option<bool>)> = pages[0]
        .links
        .iter()
        .map(|l| (l.target.as_str(), l.vault_file))
        .collect();
    assert_eq!(
        marks,
        [
            ("../outside", None),
            ("projects/in", Some(true)),
            ("nowhere", None)
        ]
    );
}

#[test]
fn a_vault_without_wiki_lists_nothing_and_a_missing_vault_has_no_docs() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(
        list_wiki(&PageCache::default(), tmp.path())
            .unwrap()
            .is_empty()
    );
    assert!(
        list_docs(&PageCache::default(), &tmp.path().join("gone"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn the_cache_rereads_a_file_whose_size_or_mtime_changed() {
    let tmp = tempfile::tempdir().unwrap();
    let vault = tmp.path();
    let path = vault.join("wiki/a.md");
    fs::create_dir_all(vault.join("wiki")).unwrap();
    fs::write(&path, "# 처음\n").unwrap();
    let cache = PageCache::default();
    let title = || list_docs(&cache, vault).unwrap()[0].page.title.clone();
    assert_eq!(title(), "처음");
    let first = fs::metadata(&path).unwrap().modified().unwrap();
    // 크기만 바뀜(시각은 되돌림)
    fs::write(&path, "# 바뀐 제목\n").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(first)
        .unwrap();
    assert_eq!(title(), "바뀐 제목");
    // 시각만 바뀜(같은 바이트 수)
    fs::write(&path, "# 다른 제목\n").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(first + std::time::Duration::from_secs(2))
        .unwrap();
    assert_eq!(
        fs::metadata(&path).unwrap().len(),
        "# 바뀐 제목\n".len() as u64
    );
    assert_eq!(title(), "다른 제목");
    // 둘 다 같으면 다시 읽지 않는다 — 같은 크기·시각으로 몰래 바꾼 글은 캐시 그대로
    let stamp = fs::metadata(&path).unwrap().modified().unwrap();
    fs::write(&path, "# 몰래 제목\n").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(stamp)
        .unwrap();
    assert_eq!(title(), "다른 제목");
}

#[test]
fn doc_scope_matches_the_old_rules() {
    for (rel, want) in [
        ("wiki/a.md", true),
        ("projects/x/raw/a.md", true),
        ("private/a.md", true),
        ("raw/a.md", false),
        ("README.md", false),
        ("wiki/.hidden/a.md", false),
        ("wiki/node_modules/a.md", false),
        ("wiki/a.txt", false),
        ("wiki/a.MD", false),
    ] {
        assert_eq!(is_vault_doc(rel), want, "{rel}");
    }
}

#[test]
fn parsing_edges() {
    assert_eq!(frontmatter_length("---\na: 1\n---\nbody"), 13);
    assert_eq!(frontmatter_length("no block"), 0);
    // 코드 펜스 뒤 링크 줄 번호는 펜스 안 줄을 센다(옛 판은 펜스를 한 줄로 셌다 — 같이 고쳤다)
    let page = parse_wiki_page("wiki/a.md", "```\n[[x]]\n```\n[[after]]\n");
    assert_eq!(page.links.len(), 1);
    assert_eq!(page.links[0].line, Some(4));
    // 겹치는 이름은 가장 짧은 경로
    let index = [
        PageRef {
            rel: "wiki/deep/x/note.md".into(),
            slug: "deep/x/note".into(),
        },
        PageRef {
            rel: "wiki/x/note.md".into(),
            slug: "x/note".into(),
        },
    ];
    assert_eq!(
        LinkResolver::new(&index).resolve("Note.MD"),
        Some("wiki/x/note.md")
    );
    assert_eq!(
        LinkResolver::new(&index).resolve("deep/x/note"),
        Some("wiki/deep/x/note.md")
    );
}

#[test]
fn korean_queries_split_into_pairs() {
    assert_eq!(
        tokenize_query("지식관리"),
        ["지식", "식관", "관리", "지식관리"]
    );
    assert_eq!(tokenize_query("검 색"), ["검", "색"]);
    assert_eq!(tokenize_query("검 rust"), ["rust"]);
    assert!(tokenize_query("the and").is_empty());
}

fn alias_bomb(levels: usize) -> String {
    let mut lines = vec!["a0: &a0 [x, x, x, x, x, x, x, x, x]".to_string()];
    for i in 1..=levels {
        let refs = vec![format!("*a{}", i - 1); 9].join(", ");
        lines.push(format!("a{i}: &a{i} [{refs}]"));
    }
    format!("---\n{}\n---\n# 폭탄\n", lines.join("\n"))
}

/// 별칭을 겹겹이 펼치는 속성 블록은 펼치기 전에 거절한다(옛 판 npm yaml maxAliasCount 와 같은 자리) — 앱이 서지 않게
#[test]
fn alias_bombs_are_invalid_frontmatter_without_expanding() {
    for levels in [5, 12] {
        let started = Instant::now();
        let page = parse_wiki_page("wiki/bomb.md", &alias_bomb(levels));
        assert!(
            started.elapsed().as_secs() < 2,
            "levels {levels}: {:?}",
            started.elapsed()
        );
        assert!(page.frontmatter.is_none(), "levels {levels}");
        assert!(
            matches!(
                page.frontmatter_error,
                Some(FrontmatterError::Invalid { .. })
            ),
            "levels {levels}"
        );
    }
    // 몇 번 쓰는 별칭은 그대로 펼친다
    let page = parse_wiki_page("wiki/ok.md", "---\nb: &b {k: 1}\nc: [*b, *b]\n---\n");
    assert_eq!(page.frontmatter.unwrap()["c"][1]["k"], 1);
}

/// 수백 쪽 볼트 — 첫 목록(파싱)·검색과 캐시를 쓰는 다음 검색이 화면을 세우지 않는다
#[test]
fn hundreds_of_pages_index_and_search_quickly() {
    let tmp = tempfile::tempdir().unwrap();
    let vault = tmp.path();
    fs::create_dir_all(vault.join("wiki/topics")).unwrap();
    for i in 0..800 {
        let body = format!(
            "---\ntitle: 노트 {i}\ntags: [주제{m}, 공통]\n---\n# 노트 {i}\n\n{}\n[[노트-{n}]] #태그{m}\n",
            "지식 관리와 검색 품질을 다룬다. Knowledge graphs connect notes. ".repeat(20),
            m = i % 7,
            n = (i + 1) % 800
        );
        fs::write(vault.join(format!("wiki/topics/노트-{i}.md")), body).unwrap();
    }
    let cache = PageCache::default();
    let started = Instant::now();
    let pages: Vec<_> = list_docs(&cache, vault)
        .unwrap()
        .into_iter()
        .map(|d| d.page)
        .collect();
    let hits = search_vault(&pages, "지식 관리 검색", None);
    let cold = started.elapsed();
    assert_eq!(pages.len(), 800);
    assert_eq!(hits.len(), 20);
    let started = Instant::now();
    let pages: Vec<_> = list_docs(&cache, vault)
        .unwrap()
        .into_iter()
        .map(|d| d.page)
        .collect();
    let tagged = search_vault(&pages, "#주제3 graphs", None);
    let warm = started.elapsed();
    assert_eq!(tagged.len(), 20);
    eprintln!("800 pages: cold {cold:?}, warm {warm:?}");
    // 디버그 빌드 기준 넉넉한 상한 — 막힘(끝나지 않음)을 잡는다
    assert!(cold.as_secs() < 20, "cold {cold:?}");
    assert!(warm.as_secs() < 20, "warm {warm:?}");
}
