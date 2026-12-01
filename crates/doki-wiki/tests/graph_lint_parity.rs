//! 픽스처 동결 — `fixtures/graph-lint-parity.json` 은 Electron 판(TS)이 쓴 기대값이고 재생성 원본은 지웠다. 고치지 않는다.
//! 그 대조표와
//! 같은 픽스처 볼트에서 그래프 입력·점·선·구조 점검·링크 없는 언급을 맞춘다(AC-15). 가중치는 1e-9 상대.
//! ui-hangul-ignore: 개발자 주석

use std::path::{Path, PathBuf};

use doki_wiki::{
    PageCache, build_graph, lint_structure, list_graph_pages, vault_mentions, wiki_pages,
};
use serde_json::{Value, json};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn expected() -> Value {
    let text =
        std::fs::read_to_string(fixtures().join("graph-lint-parity.json")).expect("parity json");
    serde_json::from_str(&text).expect("parity json parses")
}

fn vault() -> PathBuf {
    fixtures().join("parity-vault")
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= b.abs().max(1.0) * 1e-9
}

#[test]
fn graph_pages_nodes_and_edges_match_ts() {
    let want = expected();
    let pages = list_graph_pages(&PageCache::default(), &vault()).expect("graph pages");
    assert_eq!(serde_json::to_value(&pages).unwrap(), want["graphPages"]);
    let graph = build_graph(&pages);
    let nodes: Vec<Value> = graph
        .nodes
        .iter()
        .map(|n| json!({ "key": n.key, "rel": n.rel, "label": n.label, "ghost": n.ghost }))
        .collect();
    assert_eq!(Value::Array(nodes), want["nodes"]);
    let edges = want["edges"].as_array().expect("edges");
    assert!(edges.len() >= 20, "too few edges: {}", edges.len());
    assert_eq!(graph.edges.len(), edges.len());
    for (got, w) in graph.edges.iter().zip(edges) {
        let label = format!("{} → {}", got.source, got.target);
        assert_eq!(got.source, w["source"].as_str().unwrap(), "{label}");
        assert_eq!(got.target, w["target"].as_str().unwrap(), "{label}");
        assert_eq!(
            u64::from(got.direct),
            w["direct"].as_u64().unwrap(),
            "{label}"
        );
        assert_eq!(
            u64::from(got.source_overlap),
            w["sourceOverlap"].as_u64().unwrap(),
            "{label}"
        );
        assert_eq!(
            u64::from(got.type_affinity),
            w["typeAffinity"].as_u64().unwrap(),
            "{label}"
        );
        assert!(
            close(got.adamic_adar, w["adamicAdar"].as_f64().unwrap()),
            "{label} adamic {}",
            got.adamic_adar
        );
        assert!(
            close(got.weight, w["weight"].as_f64().unwrap()),
            "{label} weight {}",
            got.weight
        );
    }
    assert!(graph.nodes.iter().any(|n| n.ghost), "fixture has ghosts");
}

#[test]
fn structure_lint_matches_ts() {
    let pages = wiki_pages(&PageCache::default(), &vault()).expect("wiki pages");
    let got = serde_json::to_value(lint_structure(&pages)).unwrap();
    let want = expected()["structure"].clone();
    assert!(want.as_array().unwrap().len() >= 10);
    assert_eq!(got, want);
}

#[test]
fn unlinked_mentions_match_ts() {
    let want = expected()["mentions"].as_array().expect("mentions").clone();
    assert!(want.len() >= 3, "too few mention cases");
    let cache = PageCache::default();
    let mut got = Vec::new();
    let mut rels: Vec<String> = doki_wiki::list_wiki(&cache, &vault())
        .unwrap()
        .into_iter()
        .map(|p| p.rel)
        .collect();
    rels.extend([
        "projects/doki/README.md".to_string(),
        "README.md".to_string(),
    ]);
    for rel in rels {
        let mentions = vault_mentions(&cache, &vault(), &rel, 50).unwrap();
        if !mentions.is_empty() {
            got.push(json!({ "rel": rel, "mentions": mentions }));
        }
    }
    assert_eq!(Value::Array(got), Value::Array(want));
}
