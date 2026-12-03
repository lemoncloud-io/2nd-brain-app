//! 그래프 노드·간선 — Electron 판 `src/shared/wiki/graph.ts` buildGraph 의 결정론 부분(커뮤니티 묶기 Louvain 은
//! 화면이 graphology 로 한다). 노드 = 페이지 + 끊긴 대상 유령, 간선 = 직접 링크 쌍 ∪ 출처를 공유하는 페이지 쌍,
//! 가중치 = 직접 3 + 공유 출처 4×n + Adamic-Adar 1.5×Σ1/ln(deg) + 같은 type 1. ui-hangul-ignore: 개발자 주석

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use serde_json::Value;

use crate::docs::GraphPageInput;
use crate::parse::{LinkResolver, PageRef};

const W_DIRECT: f64 = 3.0;
const W_SOURCE: f64 = 4.0;
const W_ADAMIC: f64 = 1.5;
const W_TYPE: f64 = 1.0;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GraphNode {
    /// 페이지는 rel, 유령은 `ghost:<target>`
    pub key: String,
    pub rel: Option<String>,
    pub label: String,
    pub ghost: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphEdge {
    pub source: String,
    pub target: String,
    pub weight: f64,
    pub direct: u8,
    pub source_overlap: u32,
    pub adamic_adar: f64,
    pub type_affinity: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WikiGraph {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
}

fn sources_of(page: &GraphPageInput) -> Vec<String> {
    match page.frontmatter.as_ref().and_then(|fm| fm.get("sources")) {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

fn type_of(page: &GraphPageInput) -> Option<&str> {
    match page.frontmatter.as_ref().and_then(|fm| fm.get("type")) {
        Some(Value::String(t)) if !t.is_empty() => Some(t),
        _ => None,
    }
}

/// `raw/`·`Clippings/` 대상은 위키 노드가 아니다 — 유령도 만들지 않는다
fn non_wiki(target: &str) -> bool {
    target.starts_with("raw/") || target.starts_with("Clippings/")
}

/// JS 문자열 `<` — UTF-16 단위 순서(쌍 열쇠의 앞뒤를 같은 규칙으로 고른다)
fn js_less(a: &str, b: &str) -> bool {
    a.encode_utf16().lt(b.encode_utf16())
}

fn pair_key(a: &str, b: &str) -> (String, String) {
    if js_less(a, b) {
        (a.to_string(), b.to_string())
    } else {
        (b.to_string(), a.to_string())
    }
}

#[allow(clippy::too_many_lines)] // 옛 판 buildGraph 와 같은 순서로 한 함수에 둔다 — 나란히 읽고 대조한다
pub fn build_graph(pages: &[GraphPageInput]) -> WikiGraph {
    let index: Vec<PageRef> = pages
        .iter()
        .map(|p| PageRef {
            rel: p.rel.clone(),
            slug: p.slug.clone(),
        })
        .collect();
    let by_rel: HashMap<&str, &GraphPageInput> =
        pages.iter().map(|p| (p.rel.as_str(), p)).collect();
    let mut rel_of_slug: HashMap<&str, &str> = HashMap::new();
    for r in &index {
        // Map 생성자처럼 같은 slug 는 뒤 것이 이긴다
        rel_of_slug.insert(r.slug.as_str(), r.rel.as_str());
    }
    let resolver = LinkResolver::new(&index);
    let resolve = |target: &str| -> Option<String> {
        rel_of_slug
            .get(target)
            .map(|r| (*r).to_string())
            .or_else(|| resolver.resolve(target).map(str::to_string))
    };

    let mut nodes: Vec<GraphNode> = Vec::new();
    let mut node_keys: HashSet<String> = HashSet::new();
    for p in pages {
        if node_keys.insert(p.rel.clone()) {
            nodes.push(GraphNode {
                key: p.rel.clone(),
                rel: Some(p.rel.clone()),
                label: p.slug.clone(),
                ghost: false,
            });
        }
    }
    let mut links_of: Vec<(String, Vec<String>)> = Vec::new();
    for p in pages {
        let mut targets = Vec::new();
        for link in &p.links {
            let t = link.target.as_str();
            if t.is_empty() || non_wiki(t) || t == p.slug || t == p.rel {
                continue;
            }
            match resolve(t) {
                Some(rel) if rel == p.rel => {}
                Some(rel) => targets.push(rel),
                None if link.vault_file == Some(true) => {}
                None => {
                    let key = format!("ghost:{t}");
                    if node_keys.insert(key.clone()) {
                        nodes.push(GraphNode {
                            key: key.clone(),
                            rel: None,
                            label: t.to_string(),
                            ghost: true,
                        });
                    }
                    targets.push(key);
                }
            }
        }
        // Map.set — 같은 rel 이 두 번 오면 자리는 처음, 값은 나중
        if let Some(slot) = links_of.iter_mut().find(|(rel, _)| *rel == p.rel) {
            slot.1 = targets;
        } else {
            links_of.push((p.rel.clone(), targets));
        }
    }

    let mut direct_pairs: HashSet<(String, String)> = HashSet::new();
    for (rel, targets) in &links_of {
        for t in targets {
            direct_pairs.insert(pair_key(rel, t));
        }
    }
    let mut neighbors: HashMap<String, HashSet<String>> = HashMap::new();
    for (rel, targets) in &links_of {
        let mut set = neighbors.remove(rel).unwrap_or_default();
        for t in targets {
            set.insert(t.clone());
            if t == rel {
                continue;
            }
            neighbors.entry(t.clone()).or_default().insert(rel.clone());
        }
        neighbors.insert(rel.clone(), set);
    }
    let adamic_of = |a: &str, b: &str| -> f64 {
        let Some(set_b) = neighbors.get(b) else {
            return 0.0;
        };
        let mut sum = 0.0;
        // Set 순회 순서는 넣은 순서지만 합은 순서와 무관하게 같은 항을 더한다 — 끝자리는 대조가 본다
        let mut common: Vec<&String> = neighbors
            .get(a)
            .map(|s| s.iter().filter(|c| set_b.contains(*c)).collect())
            .unwrap_or_default();
        common.sort();
        for c in common {
            let d = neighbors.get(c).map_or(0, HashSet::len);
            if d > 1 {
                #[allow(clippy::cast_precision_loss)] // 이웃 수는 2^53 보다 훨씬 작다
                let d = d as f64;
                sum += 1.0 / d.ln();
            }
        }
        W_ADAMIC * sum
    };

    let sources: HashMap<&str, Vec<String>> = pages
        .iter()
        .map(|p| (p.rel.as_str(), sources_of(p)))
        .collect();
    let shared = |a: &str, b: &str| -> u32 {
        let sb = sources.get(b).cloned().unwrap_or_default();
        let n = sources
            .get(a)
            .map_or(0, |sa| sa.iter().filter(|s| sb.contains(s)).count());
        u32::try_from(n).unwrap_or(u32::MAX)
    };
    let mut candidates: Vec<(String, String)> = Vec::new();
    for (rel, targets) in &links_of {
        for t in targets {
            candidates.push((rel.clone(), t.clone()));
        }
    }
    for (i, a) in pages.iter().enumerate() {
        for b in &pages[i + 1..] {
            if shared(&a.rel, &b.rel) > 0 {
                candidates.push((a.rel.clone(), b.rel.clone()));
            }
        }
    }
    let mut edges = Vec::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    for (rel, t) in candidates {
        let key = pair_key(&rel, &t);
        if !seen.insert(key.clone()) {
            continue;
        }
        let a = by_rel.get(rel.as_str()).copied();
        let b = if t.starts_with("ghost:") {
            None
        } else {
            by_rel.get(t.as_str()).copied()
        };
        let overlap = match (a, b) {
            (Some(a), Some(b)) => shared(&a.rel, &b.rel),
            _ => 0,
        };
        let type_affinity = match (a.and_then(type_of), b.and_then(type_of)) {
            (Some(x), Some(y)) if x == y => 1,
            _ => 0,
        };
        let direct = u8::from(direct_pairs.contains(&key));
        let adamic_adar = if b.is_some() {
            adamic_of(&rel, &t)
        } else {
            0.0
        };
        let weight = f64::from(direct) * W_DIRECT
            + f64::from(overlap) * W_SOURCE
            + adamic_adar
            + f64::from(type_affinity) * W_TYPE;
        edges.push(GraphEdge {
            source: rel,
            target: t,
            weight,
            direct,
            source_overlap: overlap,
            adamic_adar,
            type_affinity,
        });
    }
    WikiGraph { nodes, edges }
}
