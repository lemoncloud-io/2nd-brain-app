//! 픽스처 동결 — `fixtures/search-parity.json` 은 Electron 판(TS)이 쓴 기대값이고 재생성 원본(`src/main` 의 대조 테스트)은 지웠다. 고치지 않는다.
//! 그 대조표와
//! 같은 픽스처 볼트에서 Rust 판의 파싱·태그·검색 답을 맞춘다. 점수는 부동소수 끝자리(1e-9 상대)까지,
//! 순서·스니펫·링크 줄 번호는 그대로 같아야 한다. ui-hangul-ignore: 개발자 주석

use std::path::{Path, PathBuf};

use doki_wiki::{PageCache, list_docs, list_wiki, search_vault, tag_index};
use serde_json::{Value, json};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn expected() -> Value {
    let text = std::fs::read_to_string(fixtures().join("search-parity.json")).expect("parity json");
    serde_json::from_str(&text).expect("parity json parses")
}

#[test]
fn docs_match_ts() {
    let vault = fixtures().join("parity-vault");
    let docs = list_docs(&PageCache::default(), &vault).expect("list docs");
    let actual: Vec<Value> = docs
        .iter()
        .map(|d| {
            json!({
                "rel": d.page.rel,
                "slug": d.page.slug,
                "title": d.page.title,
                "tags": d.page.tags,
                "links": d.links,
            })
        })
        .collect();
    let want = expected()["docs"].as_array().expect("docs").clone();
    assert_eq!(actual.len(), want.len());
    for (a, w) in actual.iter().zip(&want) {
        assert_eq!(a, w, "doc {}", w["rel"]);
    }
}

#[test]
fn wiki_list_matches_ts() {
    let vault = fixtures().join("parity-vault");
    let pages = list_wiki(&PageCache::default(), &vault).expect("list wiki");
    let actual: Vec<Value> = pages
        .iter()
        .map(|p| {
            let mut row = json!({
                "rel": p.rel,
                "slug": p.slug,
                "title": p.title,
                "frontmatter": p.frontmatter,
                "links": p.links,
                // 바이트 수는 정수 — f64 그대로면 64.0 과 64 가 다른 Value 로 비교된다
                "size": format!("{}", p.size).parse::<u64>().expect("whole size"),
            });
            if let Some(err) = &p.frontmatter_error {
                // 원문 오류 문구는 YAML 라이브러리마다 달라 종류만 맞춘다
                row["frontmatterError"] = serde_json::to_value(err).expect("error")["kind"].clone();
            }
            row
        })
        .collect();
    let want = expected()["wiki"].as_array().expect("wiki").clone();
    assert_eq!(actual.len(), want.len());
    for (a, w) in actual.iter().zip(&want) {
        assert_eq!(a, w, "wiki {}", w["rel"]);
    }
}

#[test]
fn tag_index_matches_ts() {
    let vault = fixtures().join("parity-vault");
    let docs = list_docs(&PageCache::default(), &vault).expect("list docs");
    let index = tag_index(
        docs.iter()
            .map(|d| (d.page.rel.as_str(), d.page.tags.as_slice())),
    );
    assert_eq!(
        serde_json::to_value(index).expect("tags"),
        expected()["tags"]
    );
}

#[test]
fn search_matches_ts() {
    let vault = fixtures().join("parity-vault");
    let docs = list_docs(&PageCache::default(), &vault).expect("list docs");
    let pages: Vec<_> = docs.into_iter().map(|d| d.page).collect();
    let cases = expected()["searches"].as_array().expect("searches").clone();
    let mut korean_partial = 0;
    let mut answered = 0;
    for case in &cases {
        let query = case["query"].as_str().expect("query");
        let limit = case["limit"]
            .as_u64()
            .map(|n| usize::try_from(n).expect("limit"));
        let hits = search_vault(&pages, query, limit);
        let want = case["hits"].as_array().expect("hits");
        let got: Vec<&str> = hits.iter().map(|h| h.rel.as_str()).collect();
        let wanted: Vec<&str> = want
            .iter()
            .map(|h| h["rel"].as_str().expect("rel"))
            .collect();
        assert_eq!(got, wanted, "order for {query:?}");
        if !got.is_empty() {
            answered += 1;
        }
        for (hit, w) in hits.iter().zip(want) {
            assert_eq!(hit.title, w["title"].as_str().expect("title"), "{query:?}");
            assert_eq!(
                hit.snippet,
                w["snippet"].as_str().expect("snippet"),
                "{query:?}"
            );
            let score = w["score"].as_f64().expect("score");
            assert!(
                (hit.score - score).abs() <= score.abs() * 1e-9,
                "score for {query:?} {}: {} vs {score}",
                hit.rel,
                hit.score
            );
        }
        // 한글 부분 일치 — 띄어 쓴 `지식 관리` 가 붙여 쓴 `지식관리` 문서를 찾는다
        if query == "지식 관리" && got.first() == Some(&"wiki/지식관리.md") {
            korean_partial += 1;
        }
    }
    assert!(cases.len() >= 30, "parity table too small: {}", cases.len());
    assert!(answered >= 30, "too few queries with hits: {answered}");
    assert_eq!(korean_partial, 1, "Korean partial-match case missing");
}
