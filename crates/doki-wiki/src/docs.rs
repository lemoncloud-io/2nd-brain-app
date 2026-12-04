//! 보관함 문서 목록 — 검색·채팅 근거(문서 루트)와 위키 목록(`wiki/`)을 파싱 캐시와 함께(Electron 판 `wiki-service.ts`
//! list·listDocs, `vault-scope.ts` vaultDocPaths). 바뀌지 않은 파일은 stat 만 하고 캐시를 쓴다. ui-hangul-ignore: 개발자 주석

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::UNIX_EPOCH;

use serde::Serialize;
use serde_json::{Map, Value};
use specta::Type;

use crate::collate::Collator;
use crate::par::par_map;
use crate::parse::{FrontmatterError, LinkResolver, PageRef, WikiLink, WikiPage, parse_wiki_page};
use crate::search::{SearchEntry, SearchHit, SearchText, SearchablePage, search_entries};
use crate::tags::page_tags;

/// 읽기 루트 — 사람이 읽을 문서가 사는 곳. `raw/`·`Clippings/`(위키화 전 원본)·`templates/`·맨 위 규칙 파일은 뺀다
pub const DOC_ROOTS: &[&str] = &["wiki", "projects", "outputs", "areas", "docs", "private"];

/// 파싱 캐시 상한 — 보관함을 옮겨 다녀도 옛 항목이 쌓이지 않게
const PAGE_CACHE_MAX: usize = 5000;

/// 더 큰 보관함을 보면 그 문서 수까지 늘린다 — 작으면 볼 때마다 제 항목을 밀어내고 전부 다시 파싱한다.
/// 그래도 본문을 담는 캐시라 여기서 멈춘다
const PAGE_CACHE_CEILING: usize = 20_000;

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

/// `wiki/` 하위 모든 md — wiki/ 가 없으면(아무 폴더) 빈 목록. 폴더마다 이름순(바이트)으로 깊이 먼저 —
/// 옛 판 readdirSync(libuv 가 이름순으로 준다)와 같은 순서라 구조 점검 결과 순서가 같다
fn wiki_paths(vault: &Path) -> Vec<(PathBuf, String)> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<(PathBuf, String)>) -> io::Result<()> {
        let mut entries = fs::read_dir(dir)?.collect::<io::Result<Vec<_>>>()?;
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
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

/// 파싱한 문서 하나 — 태그·검색용 글은 처음 쓸 때 한 번만 만든다(위키 목록·그래프는 쓰지 않는다)
pub(crate) struct CachedPage {
    page: WikiPage,
    tags: OnceLock<Vec<String>>,
    text: OnceLock<SearchText>,
}

impl CachedPage {
    fn new(page: WikiPage) -> Self {
        Self {
            page,
            tags: OnceLock::new(),
            text: OnceLock::new(),
        }
    }

    fn tags(&self) -> &[String] {
        self.tags
            .get_or_init(|| page_tags(self.page.frontmatter.as_ref(), &self.page.body))
    }

    fn entry(&self) -> SearchEntry<'_> {
        SearchEntry {
            rel: &self.page.rel,
            title: &self.page.title,
            body: &self.page.body,
            tags: self.tags(),
            text: self.text.get_or_init(|| {
                SearchText::new(&self.page.title, &self.page.slug, &self.page.body)
            }),
        }
    }
}

#[derive(Clone)]
struct Cached {
    mtime_ms: f64,
    size: u64,
    page: Arc<CachedPage>,
}

type CacheKey = (PathBuf, String);

#[derive(Default)]
struct CacheInner {
    /// 보관함 → rel 별 마지막 mtime·크기의 파싱 결과 — 같으면 파일을 다시 읽지 않는다
    vaults: HashMap<PathBuf, HashMap<String, Cached>>,
    /// 넣은 순서 — 넘치면 가장 오래된 것부터 버린다
    order: VecDeque<CacheKey>,
    /// 지금까지 읽은 가장 큰 목록
    largest: usize,
    /// 마지막 문서 목록(바이트순 경로)과 그 정렬 — 목록이 그대로면 다시 정렬하지 않는다
    sorted: Option<(Vec<String>, Arc<Vec<usize>>)>,
}

#[derive(Default)]
pub struct PageCache {
    inner: Mutex<CacheInner>,
}

type Stamp = (f64, u64);

/// 파일의 (시각, 크기) — 캐시를 다시 쓸지 정한다
fn stamp(meta: &fs::Metadata) -> Stamp {
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0);
    (mtime, meta.len())
}

/// 연 파일에서 시각·크기를 먼저 보고 읽는다 — 읽는 사이 바뀌면 다음에 시각이 달라 다시 읽는다
fn load(full: &Path, rel: &str) -> io::Result<Cached> {
    let mut file = fs::File::open(full)?;
    let (mtime_ms, size) = stamp(&file.metadata()?);
    let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or(0) + 1);
    file.read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    Ok(Cached {
        mtime_ms,
        size,
        page: Arc::new(CachedPage::new(parse_wiki_page(rel, &text))),
    })
}

impl PageCache {
    fn lock(&self) -> MutexGuard<'_, CacheInner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn read(&self, vault: &Path, full: &Path, rel: &str) -> io::Result<Cached> {
        let mut read = self.read_all(vault, &[(full.to_path_buf(), rel.to_string())])?;
        Ok(read.remove(0))
    }

    /// 파일마다 시각·크기를 보고 바뀐 것만 다시 읽는다 — 답은 준 순서, 실패하면 그 순서의 첫 실패
    fn read_all(&self, vault: &Path, paths: &[(PathBuf, String)]) -> io::Result<Vec<Cached>> {
        let hits = self.unchanged(vault, paths);
        let todo: Vec<&(PathBuf, String)> = paths
            .iter()
            .zip(&hits)
            .filter(|(_, hit)| hit.is_none())
            .map(|(path, _)| path)
            .collect();
        let mut loaded = par_map(&todo, |(full, rel)| load(full, rel)).into_iter();
        let mut out = Vec::with_capacity(paths.len());
        let mut fresh = Vec::new();
        let mut first_error = None;
        for ((_, rel), hit) in paths.iter().zip(hits) {
            if let Some(hit) = hit {
                out.push(hit);
                continue;
            }
            match loaded.next() {
                Some(Ok(entry)) => {
                    fresh.push((rel, entry.clone()));
                    out.push(entry);
                }
                Some(Err(err)) => {
                    first_error.get_or_insert(err);
                }
                None => {}
            }
        }
        if !fresh.is_empty() {
            self.keep(vault, fresh, paths.len());
        }
        match first_error {
            Some(err) => Err(err),
            None => Ok(out),
        }
    }

    /// 시각·크기가 그대로인 문서 — 처음 보는 보관함이면 stat 도 하지 않는다(여는 김에 본다)
    fn unchanged(&self, vault: &Path, paths: &[(PathBuf, String)]) -> Vec<Option<Cached>> {
        let known: Vec<Option<Cached>> = {
            let guard = self.lock();
            let pages = guard.vaults.get(vault);
            paths
                .iter()
                .map(|(_, rel)| pages?.get(rel).cloned())
                .collect()
        };
        let pairs: Vec<_> = paths.iter().zip(known).collect();
        par_map(&pairs, |((full, _), known)| {
            let known = known.as_ref()?;
            // 못 보면 바뀐 것으로 친다 — 사유는 읽을 때 난다
            let (mtime, size) = stamp(&fs::metadata(full).ok()?);
            (known.mtime_ms.to_bits() == mtime.to_bits() && known.size == size)
                .then(|| known.clone())
        })
    }

    /// 상한은 지금까지 읽은 가장 큰 목록을 따른다 — 짧은 목록을 읽었다고 줄이면 다음 검색이 큰 보관함을 다시 파싱한다
    fn keep(&self, vault: &Path, fresh: Vec<(&String, Cached)>, listed: usize) {
        let mut guard = self.lock();
        let CacheInner {
            vaults,
            order,
            largest,
            ..
        } = &mut *guard;
        *largest = listed.max(*largest);
        let cap = (*largest).clamp(PAGE_CACHE_MAX, PAGE_CACHE_CEILING);
        for (rel, entry) in fresh {
            let replaced = vaults
                .entry(vault.to_path_buf())
                .or_default()
                .insert(rel.clone(), entry);
            if replaced.is_none() {
                order.push_back((vault.to_path_buf(), rel.clone()));
            }
        }
        while order.len() > cap
            && let Some((old_vault, old_rel)) = order.pop_front()
        {
            if let Some(pages) = vaults.get_mut(&old_vault) {
                pages.remove(&old_rel);
                if pages.is_empty() {
                    vaults.remove(&old_vault);
                }
            }
        }
    }

    /// 경로의 정렬 — 유니코드 정렬은 비싸서 목록이 지난번과 같으면 그 답을 쓴다
    fn sorted(&self, paths: &[(PathBuf, String)]) -> Arc<Vec<usize>> {
        if let Some((rels, order)) = &self.lock().sorted
            && rels.len() == paths.len()
            && rels.iter().zip(paths).all(|(a, (_, b))| a == b)
        {
            return order.clone();
        }
        let collator = Collator::new();
        let mut order: Vec<usize> = (0..paths.len()).collect();
        order.sort_by(|a, b| collator.cmp(&paths[*a].1, &paths[*b].1));
        let order = Arc::new(order);
        let rels = paths.iter().map(|(_, rel)| rel.clone()).collect();
        self.lock().sorted = Some((rels, order.clone()));
        order
    }

    /// 문서 루트의 문서 — 정렬한 경로순
    fn docs(&self, vault: &Path) -> io::Result<Vec<Cached>> {
        let paths = vault_doc_paths(vault)?;
        let read = self.read_all(vault, &paths)?;
        Ok(self
            .sorted(&paths)
            .iter()
            .map(|at| read[*at].clone())
            .collect())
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
    let docs = cache.docs(vault)?;
    Ok(par_map(&docs, |cached| {
        let page = &cached.page.page;
        VaultDoc {
            page: SearchablePage {
                rel: page.rel.clone(),
                slug: page.slug.clone(),
                title: page.title.clone(),
                body: page.body.clone(),
                tags: cached.page.tags().to_vec(),
            },
            links: page.links.clone(),
            mtime_ms: cached.mtime_ms,
        }
    }))
}

/// 문서 이름 목록 한 줄 — 본문·태그는 만들지 않는다
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocTitle {
    pub rel: String,
    pub title: String,
}

/// `list_docs` 와 같은 문서·순서의 이름만
pub fn list_doc_titles(cache: &PageCache, vault: &Path) -> io::Result<Vec<DocTitle>> {
    Ok(cache
        .docs(vault)?
        .iter()
        .map(|cached| DocTitle {
            rel: cached.page.page.rel.clone(),
            title: cached.page.page.title.clone(),
        })
        .collect())
}

/// 보관함 검색 한 번 — `list_docs` 로 읽어 `search_vault` 로 찾는 것과 같은 답. 본문을 복사하지 않고 캐시한 글에서 센다
pub fn search_docs(
    cache: &PageCache,
    vault: &Path,
    query: &str,
    limit: Option<usize>,
) -> io::Result<Vec<SearchHit>> {
    let docs = cache.docs(vault)?;
    let entries = par_map(&docs, |cached| cached.page.entry());
    Ok(search_entries(&entries, query, limit))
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

/// 링크를 가진 목록 한 줄 — 보관함 파일 링크 표시가 위키 목록·그래프 입력 둘에 같이 붙는다
pub trait LinkedPage {
    fn page_ref(&self) -> PageRef;
    fn links_mut(&mut self) -> &mut Vec<WikiLink>;
}

impl LinkedPage for WikiListEntry {
    fn page_ref(&self) -> PageRef {
        PageRef {
            rel: self.rel.clone(),
            slug: self.slug.clone(),
        }
    }
    fn links_mut(&mut self) -> &mut Vec<WikiLink> {
        &mut self.links
    }
}

impl LinkedPage for GraphPageInput {
    fn page_ref(&self) -> PageRef {
        PageRef {
            rel: self.rel.clone(),
            slug: self.slug.clone(),
        }
    }
    fn links_mut(&mut self) -> &mut Vec<WikiLink> {
        &mut self.links
    }
}

/// 목록의 페이지로 풀리지 않는 링크 중 보관함에 실제 파일이 있는 것에 `vault_file` 을 단다
pub fn mark_vault_file_links<T: LinkedPage>(vault: &Path, pages: &mut [T]) {
    let index: Vec<PageRef> = pages.iter().map(LinkedPage::page_ref).collect();
    let resolver = LinkResolver::new(&index);
    let mut known: HashMap<String, bool> = HashMap::new();
    for page in pages.iter_mut() {
        for link in page.links_mut() {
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
    for cached in cache.read_all(vault, &wiki_paths(vault))? {
        let page = &cached.page.page;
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
/// 그래프에서 빼는 폴더 — 위키화 전 원본·빈 양식. 어느 깊이든 이름이 같으면 뺀다(검색 범위보다 일부러 더 뺀다)
const NOT_GRAPH: &[&str] = &["raw", "Clippings", "templates"];

/// 그래프가 보는 보관함 전체 마크다운 — 경로순. 문서 루트 밖·맨 위 md 도 점이 된다(Obsidian 처럼)
pub fn graph_paths(vault: &Path) -> io::Result<Vec<(PathBuf, String)>> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<(PathBuf, String)>) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if skip(&name) || NOT_GRAPH.contains(&name.as_str()) {
                continue;
            }
            let rel = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let kind = entry.file_type()?;
            // 심링크 폴더는 따라가지 않는다
            if kind.is_dir() {
                walk(&entry.path(), &rel, out)?;
            } else if kind.is_file() && name.to_lowercase().ends_with(".md") {
                out.push((entry.path(), rel));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    if vault.is_dir() {
        walk(vault, "", &mut out)?;
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// 그래프 입력 한 줄 — 경로·이름·속성·링크
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct GraphPageInput {
    pub rel: String,
    pub slug: String,
    /// 맨 위 속성 — YAML 값 그대로(JSON). specta 가 serde_json::Value 의 i64 를 거부해 TS 쪽은 unknown 으로 적는다
    #[specta(type = Option<std::collections::HashMap<String, specta_typescript::Unknown>>)]
    pub frontmatter: Option<Map<String, Value>>,
    pub links: Vec<WikiLink>,
}

/// 그래프 입력 — 보관함 전체 md, 경로순, 보관함 파일 링크 표시까지
pub fn list_graph_pages(cache: &PageCache, vault: &Path) -> io::Result<Vec<GraphPageInput>> {
    let mut pages = Vec::new();
    for cached in cache.read_all(vault, &graph_paths(vault)?)? {
        let page = &cached.page.page;
        pages.push(GraphPageInput {
            rel: page.rel.clone(),
            slug: page.slug.clone(),
            frontmatter: page.frontmatter.clone(),
            links: page.links.clone(),
        });
    }
    let collator = Collator::new();
    pages.sort_by(|a, b| collator.cmp(&a.rel, &b.rel));
    mark_vault_file_links(vault, &mut pages);
    Ok(pages)
}

/// `wiki/` 하위 모든 md 의 파싱 결과(본문 포함) — 구조 점검 입력. 보관함 파일 링크 표시까지
pub fn wiki_pages(cache: &PageCache, vault: &Path) -> io::Result<Vec<WikiPage>> {
    let pages: Vec<WikiPage> = cache
        .read_all(vault, &wiki_paths(vault))?
        .into_iter()
        .map(|cached| cached.page.page.clone())
        .collect();
    struct Marked(WikiPage);
    impl LinkedPage for Marked {
        fn page_ref(&self) -> PageRef {
            PageRef {
                rel: self.0.rel.clone(),
                slug: self.0.slug.clone(),
            }
        }
        fn links_mut(&mut self) -> &mut Vec<WikiLink> {
            &mut self.0.links
        }
    }
    let mut marked: Vec<Marked> = pages.into_iter().map(Marked).collect();
    mark_vault_file_links(vault, &mut marked);
    Ok(marked.into_iter().map(|m| m.0).collect())
}

/// 문서 하나 파싱(캐시) — 언급 찾기의 대상
pub fn read_page(cache: &PageCache, vault: &Path, rel: &str) -> io::Result<WikiPage> {
    let full = doki_vault::resolve_in_vault(vault, rel)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "outside the vault"))?;
    Ok(cache.read(vault, &full, rel)?.page.page.clone())
}
/// 보관함 문서 하나의 링크 없는 언급 — 숨김 폴더 밖 md 만, 그 문서를 못 읽으면 빈 목록(옛 판 WikiService.unlinkedMentions)
pub fn vault_mentions(
    cache: &PageCache,
    vault: &Path,
    rel: &str,
    limit: usize,
) -> io::Result<Vec<crate::mentions::Mention>> {
    if !doki_vault::is_vault_file(rel) || !rel.to_lowercase().ends_with(".md") {
        return Ok(Vec::new());
    }
    let Ok(page) = read_page(cache, vault, rel) else {
        return Ok(Vec::new());
    };
    let docs = list_docs(cache, vault)?;
    let docs: Vec<crate::mentions::MentionDoc<'_>> = docs
        .iter()
        .map(|d| crate::mentions::MentionDoc {
            rel: &d.page.rel,
            title: &d.page.title,
            body: &d.page.body,
        })
        .collect();
    Ok(crate::mentions::unlinked_mentions(
        &page.rel,
        &page.title,
        &page.slug,
        &docs,
        limit,
    ))
}
