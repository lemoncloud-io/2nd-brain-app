//! doki-wiki 단위 사례 — 대조표(search_parity)가 덮지 않는 경계: 보관함 밖 링크, 캐시 갱신, 큰 보관함 시간.
//! ui-hangul-ignore: 테스트 주석

use std::fs;
use std::path::Path;
use std::time::Instant;

use doki_wiki::{
    Collator, FrontmatterError, LinkResolver, PageCache, PageRef, SearchablePage,
    frontmatter_length, is_vault_doc, list_doc_titles, list_docs, list_wiki, parse_wiki_page,
    search_docs, search_vault, tokenize_query,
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

fn searched(cache: &PageCache, vault: &Path, query: &str) -> Vec<String> {
    search_docs(cache, vault, query, None)
        .unwrap()
        .into_iter()
        .map(|h| h.rel)
        .collect()
}

#[test]
fn a_change_shows_in_the_very_next_search() {
    let tmp = tempfile::tempdir().unwrap();
    let vault = tmp.path();
    fs::create_dir_all(vault.join("wiki")).unwrap();
    fs::write(vault.join("wiki/a.md"), "# 가\n\n사과\n").unwrap();
    // 나눠 읽는 길도 지나게 넉넉히
    for i in 0..200 {
        fs::write(vault.join(format!("wiki/z{i}.md")), "# 채움\n").unwrap();
    }
    let cache = PageCache::default();
    assert_eq!(searched(&cache, vault, "사과"), ["wiki/a.md"]);
    fs::write(vault.join("wiki/a.md"), "# 가\n\n바나나\n").unwrap();
    assert!(searched(&cache, vault, "사과").is_empty());
    assert_eq!(searched(&cache, vault, "바나나"), ["wiki/a.md"]);
    fs::write(vault.join("wiki/b.md"), "# 나\n\n포도\n").unwrap();
    assert_eq!(searched(&cache, vault, "포도"), ["wiki/b.md"]);
    fs::rename(vault.join("wiki/b.md"), vault.join("wiki/0.md")).unwrap();
    assert_eq!(searched(&cache, vault, "포도"), ["wiki/0.md"]);
    fs::remove_file(vault.join("wiki/0.md")).unwrap();
    assert!(searched(&cache, vault, "포도").is_empty());
    let titles: Vec<String> = list_doc_titles(&cache, vault)
        .unwrap()
        .into_iter()
        .map(|d| d.rel)
        .collect();
    let docs: Vec<String> = list_docs(&cache, vault)
        .unwrap()
        .into_iter()
        .map(|d| d.page.rel)
        .collect();
    assert_eq!(titles, docs);
}

/// 원래 식을 그대로 옮긴 대조판 — `search_docs`·`search_vault` 는 이 답과 점수까지 같아야 한다
fn reference(pages: &[SearchablePage], query: &str, limit: usize) -> Vec<(String, u64)> {
    let phrase = query.trim().to_lowercase();
    let mut terms: Vec<String> = Vec::new();
    for t in tokenize_query(&phrase).into_iter().chain([phrase]) {
        if !terms.contains(&t) {
            terms.push(t);
        }
    }
    let docs: Vec<(String, String)> = pages
        .iter()
        .map(|p| {
            (
                format!("{} {}", p.title, p.slug).to_lowercase(),
                p.body.to_lowercase(),
            )
        })
        .collect();
    let len = |s: &str| s.encode_utf16().count();
    let n = docs.len() as f64;
    let avg_title = docs.iter().map(|d| len(&d.0)).sum::<usize>() as f64 / n;
    let avg_body = docs.iter().map(|d| len(&d.1)).sum::<usize>() as f64 / n;
    let weight = |tf: usize, length: usize, avg: f64| {
        if tf == 0 {
            return 0.0;
        }
        let tf = tf as f64;
        (tf * 2.2) / (tf + 1.2 * (1.0 - 0.75 + (0.75 * length as f64) / avg))
    };
    let idf: Vec<f64> = terms
        .iter()
        .map(|t| {
            let df = docs
                .iter()
                .filter(|(title, body)| title.contains(t.as_str()) || body.contains(t.as_str()))
                .count() as f64;
            ((n - df + 0.5) / (df + 0.5) + 1.0).ln()
        })
        .collect();
    let mut scored: Vec<(String, f64)> = Vec::new();
    for (page, (title, body)) in pages.iter().zip(&docs) {
        let mut score = 0.0;
        for (t, idf) in terms.iter().zip(&idf) {
            score += idf
                * (3.0 * weight(title.matches(t.as_str()).count(), len(title), avg_title)
                    + weight(body.matches(t.as_str()).count(), len(body), avg_body));
        }
        if score > 0.0 {
            scored.push((page.rel.clone(), score));
        }
    }
    let collator = Collator::new();
    scored.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| collator.cmp(&a.0, &b.0)));
    scored
        .into_iter()
        .take(limit)
        .map(|(rel, score)| (rel, score.to_bits()))
        .collect()
}

#[test]
fn search_docs_matches_search_vault() {
    let tmp = tempfile::tempdir().unwrap();
    let vault = tmp.path();
    let words = [
        "지식",
        "관리",
        "검색",
        "Graph",
        "c++",
        "ㅋㅋㅋㅋ",
        "aaaa",
        "İstanbul",
        "회의록",
    ];
    for i in 0..300usize {
        let dir = vault.join(["wiki", "docs", "projects/나"][i % 3]);
        fs::create_dir_all(&dir).unwrap();
        let mut body = format!(
            "---\ntitle: {} {i}\ntags: [태그{}]\n---\n",
            words[i % 9],
            i % 4
        );
        for n in 0..(i % 40) {
            body.push_str(words[(i * 7 + n * 5) % 9]);
            body.push_str(if n % 3 == 0 { "" } else { " " });
        }
        fs::write(dir.join(format!("{}.md", i % 100)), body).unwrap();
    }
    let cache = PageCache::default();
    let pages: Vec<_> = list_docs(&cache, vault)
        .unwrap()
        .into_iter()
        .map(|d| d.page)
        .collect();
    let queries = [
        "지식 관리",
        "ㅋㅋ",
        "aa",
        "c++",
        "istanbul",
        "회의록",
        "graph 검색",
        "지식관리",
        "없는낱말",
    ];
    for query in queries {
        for limit in [1, 7, 20, 1000] {
            let hits = search_docs(&cache, vault, query, Some(limit)).unwrap();
            assert_eq!(
                hits,
                search_vault(&pages, query, Some(limit)),
                "{query} {limit}"
            );
            let got: Vec<(String, u64)> = hits
                .iter()
                .map(|h| (h.rel.clone(), h.score.to_bits()))
                .collect();
            assert_eq!(got, reference(&pages, query, limit), "{query} {limit}");
        }
    }
    for query in ["#태그1", "#태그1 graph", "#태그2 #태그3", "  "] {
        assert_eq!(
            search_docs(&cache, vault, query, None).unwrap(),
            search_vault(&pages, query, None),
            "{query}"
        );
    }
}

#[test]
fn a_vault_larger_than_the_cache_cap_is_not_parsed_again() {
    let tmp = tempfile::tempdir().unwrap();
    let vault = tmp.path();
    fs::create_dir_all(vault.join("wiki")).unwrap();
    for i in 0..5200 {
        fs::write(vault.join(format!("wiki/{i:05}.md")), "# 가\n").unwrap();
    }
    let cache = PageCache::default();
    let title = || list_doc_titles(&cache, vault).unwrap()[100].title.clone();
    assert_eq!(title(), "가");
    // 같은 크기·시각으로 몰래 바꾼 글 — 캐시에 남아 있으면 옛 제목 그대로다
    let path = vault.join("wiki/00100.md");
    let stamp = fs::metadata(&path).unwrap().modified().unwrap();
    fs::write(&path, "# 나\n").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(stamp)
        .unwrap();
    assert_eq!(title(), "가");
    // 그 사이 다른 문서 하나를 읽어도 밀려나지 않는다
    fs::create_dir_all(vault.join("templates")).unwrap();
    fs::write(vault.join("templates/t.md"), "# 양식\n").unwrap();
    doki_wiki::read_page(&cache, vault, "templates/t.md").unwrap();
    assert_eq!(title(), "가");
}
