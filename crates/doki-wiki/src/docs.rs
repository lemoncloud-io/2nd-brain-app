//! 보관함 문서 목록 — 검색·채팅 근거(문서 루트)와 위키 목록(`wiki/`)을 파싱 캐시와 함께(Electron 판 `wiki-service.ts`
//! list·listDocs, `vault-scope.ts` vaultDocPaths). 바뀌지 않은 파일은 stat 만 하고 캐시를 쓴다. ui-hangul-ignore: 개발자 주석

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::UNIX_EPOCH;

use serde::Serialize;
use serde_json::{Map, Value};
use specta::Type;

use crate::collate::Collator;
use crate::parse::{FrontmatterError, LinkResolver, PageRef, WikiLink, WikiPage, parse_wiki_page};
use crate::search::SearchablePage;
use crate::tags::page_tags;

/// 읽기 루트 — 사람이 읽을 문서가 사는 곳. `raw/`·`Clippings/`(위키화 전 원본)·`templates/`·맨 위 규칙 파일은 뺀다
pub const DOC_ROOTS: &[&str] = &["wiki", "projects", "outputs", "areas", "docs", "private"];

/// 파싱 캐시 상한 — 보관함을 옮겨 다녀도 옛 항목이 쌓이지 않게
const PAGE_CACHE_MAX: usize = 5000;

fn skip(name: &str) -> bool {
    name.starts_with('.') || name == "node_modules"
}

/// 보관함 상대경로가 검색·채팅이 보는 문서인가
pub fn is_vault_doc(rel: &str) -> bool {
    let segments: Vec<&str> = rel.split('/').collect();
    if segments.iter().any(|s| skip(s)) || !rel.ends_with(".md") {
        return false;
    }
    segments.len() > 1 && DOC_ROOTS.contains(&segments[0])
}

/// 문서 루트의 마크다운 — (절대경로, 상대경로), 경로순. 심링크 폴더는 따라가지 않는다
pub fn vault_doc_paths(vault: &Path) -> io::Result<Vec<(PathBuf, String)>> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<(PathBuf, String)>) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if skip(&name) {
                continue;
            }
            let rel = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let kind = entry.file_type()?;
            if kind.is_dir() {
                if prefix.is_empty() && !DOC_ROOTS.contains(&name.as_str()) {
                    continue;
                }
                walk(&entry.path(), &rel, out)?;
            } else if !prefix.is_empty() && kind.is_file() && is_vault_doc(&rel) {
                out.push((entry.path(), rel));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    if vault.is_dir() {
        walk(vault, "", &mut out)?;
    }
    out.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(out)
}

/// `wiki/` 하위 모든 md — wiki/ 가 없으면(아무 폴더) 빈 목록
fn wiki_paths(vault: &Path) -> Vec<(PathBuf, String)> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<(PathBuf, String)>) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = format!("{prefix}/{name}");
            let kind = entry.file_type()?;
            if kind.is_dir() {
                walk(&entry.path(), &rel, out)?;
            } else if kind.is_file() && name.ends_with(".md") {
                out.push((entry.path(), rel));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    if walk(&vault.join("wiki"), "wiki", &mut out).is_err() {
        return Vec::new();
    }
    out
}

#[derive(Clone)]
struct Cached {
    mtime_ms: f64,
    size: u64,
    page: Arc<WikiPage>,
}

/// rel 별 마지막 mtime·크기의 파싱 결과 — 같으면 파일을 다시 읽지 않는다
type CacheKey = (PathBuf, String);

#[derive(Default)]
struct CacheInner {
    map: HashMap<CacheKey, Cached>,
    /// 넣은 순서 — 넘치면 가장 오래된 것부터 버린다
    order: VecDeque<CacheKey>,
}

#[derive(Default)]
pub struct PageCache {
    inner: Mutex<CacheInner>,
}

fn mtime_ms(meta: &fs::Metadata) -> f64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

impl PageCache {
    fn read(&self, vault: &Path, full: &Path, rel: &str) -> io::Result<Cached> {
        let meta = fs::metadata(full)?;
        let (mtime, size) = (mtime_ms(&meta), meta.len());
        let key = (vault.to_path_buf(), rel.to_string());
        {
            let guard = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(hit) = guard.map.get(&key)
                && hit.mtime_ms.to_bits() == mtime.to_bits()
                && hit.size == size
            {
                return Ok(hit.clone());
            }
        }
        let text = String::from_utf8_lossy(&fs::read(full)?).into_owned();
        let entry = Cached {
            mtime_ms: mtime,
            size,
            page: Arc::new(parse_wiki_page(rel, &text)),
        };
        let mut guard = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let CacheInner { map, order } = &mut *guard;
        if !map.contains_key(&key) {
            if map.len() >= PAGE_CACHE_MAX
                && let Some(oldest) = order.pop_front()
            {
                map.remove(&oldest);
            }
            order.push_back(key.clone());
        }
        map.insert(key, entry.clone());
        Ok(entry)
    }
}

/// 검색·채팅·태그 입력 — 문서 루트의 문서, 본문은 속성 블록을 뺀 것
#[derive(Debug, Clone, PartialEq)]
pub struct VaultDoc {
    pub page: SearchablePage,
    pub links: Vec<WikiLink>,
    pub mtime_ms: f64,
}

pub fn list_docs(cache: &PageCache, vault: &Path) -> io::Result<Vec<VaultDoc>> {
    let mut docs = Vec::new();
    for (full, rel) in vault_doc_paths(vault)? {
        let cached = cache.read(vault, &full, &rel)?;
        let page = &cached.page;
        docs.push(VaultDoc {
            page: SearchablePage {
                rel: page.rel.clone(),
                slug: page.slug.clone(),
                title: page.title.clone(),
                body: page.body.clone(),
                tags: page_tags(page.frontmatter.as_ref(), &page.body),
            },
            links: page.links.clone(),
            mtime_ms: cached.mtime_ms,
        });
    }
    let collator = Collator::new();
    docs.sort_by(|a, b| collator.cmp(&a.page.rel, &b.page.rel));
    Ok(docs)
}

/// 위키 목록 한 줄 — 본문은 빼고(IPC 로 보관함 전체 본문이 건너가지 않게) 시각·크기를 더한다
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WikiListEntry {
    pub rel: String,
    pub slug: String,
    pub title: String,
    /// 맨 위 속성 — YAML 값 그대로(JSON). specta 가 serde_json::Value 의 i64 를 거부해 TS 쪽은 unknown 으로 적는다
    #[specta(type = Option<std::collections::HashMap<String, specta_typescript::Unknown>>)]
    pub frontmatter: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub frontmatter_error: Option<FrontmatterError>,
    pub links: Vec<WikiLink>,
    /// 늘 유한한 값 — specta 가 f64 를 `number | null` 로 내지 않게 number 로 적는다
    #[specta(type = u32)]
    pub mtime_ms: f64,
    #[specta(type = u32)]
    pub size: f64,
}

/// 위키 페이지로 풀리지 않는 링크 중 보관함에 실제 파일이 있는 것에 `vault_file` 을 단다
fn mark_vault_file_links(vault: &Path, pages: &mut [WikiListEntry]) {
    let index: Vec<PageRef> = pages
        .iter()
        .map(|p| PageRef {
            rel: p.rel.clone(),
            slug: p.slug.clone(),
        })
        .collect();
    let resolver = LinkResolver::new(&index);
    let mut known: HashMap<String, bool> = HashMap::new();
    for page in pages.iter_mut() {
        for link in &mut page.links {
            if resolver.resolve(&link.target).is_some() {
                continue;
            }
            let stem = link.target.strip_suffix(".md").unwrap_or(&link.target);
            let rel = format!("{stem}.md");
            let hit = *known.entry(rel.clone()).or_insert_with(|| {
                // 보관함 밖을 가리키는 경로(../ 등)는 resolve_in_vault 가 막는다
                doki_vault::resolve_in_vault(vault, &rel).is_some_and(|full| full.exists())
            });
            if hit {
                link.vault_file = Some(true);
            }
        }
    }
}

/// `wiki/` 하위 모든 md 목록 — 경로순, 보관함 파일 링크 표시까지
pub fn list_wiki(cache: &PageCache, vault: &Path) -> io::Result<Vec<WikiListEntry>> {
    let mut pages = Vec::new();
    for (full, rel) in wiki_paths(vault) {
        let cached = cache.read(vault, &full, &rel)?;
        let page = &cached.page;
        #[allow(clippy::cast_precision_loss)] // 파일 크기는 2^53 보다 작다
        let size = cached.size as f64;
        pages.push(WikiListEntry {
            rel: page.rel.clone(),
            slug: page.slug.clone(),
            title: page.title.clone(),
            frontmatter: page.frontmatter.clone(),
            frontmatter_error: page.frontmatter_error.clone(),
            links: page.links.clone(),
            mtime_ms: cached.mtime_ms,
            size,
        });
    }
    let collator = Collator::new();
    pages.sort_by(|a, b| collator.cmp(&a.rel, &b.rel));
    mark_vault_file_links(vault, &mut pages);
    Ok(pages)
}
