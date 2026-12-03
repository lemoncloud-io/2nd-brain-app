//! rmcp 도구 묶음 — 답은 Claude 가 읽는 글(JSON 또는 문서 원문), 오류는 invalid_params 로 이유를 적는다.
//! ui-hangul-ignore: 개발자 주석

use std::path::{Path, PathBuf};
use std::sync::Arc;

use doki_wiki::{LinkResolver, PageCache, PageRef};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::{ErrorData, ServerHandler, tool, tool_handler, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;

/// 문서 하나를 읽는 상한 — 큰 파일로 대화 창을 채우지 않는다
pub const MAX_READ_BYTES: u64 = 2 * 1024 * 1024;
const DEFAULT_LIMIT: usize = 20;
const MAX_LIMIT: usize = 100;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SearchArgs {
    /// Keywords to look for. Korean partial matches work. `#tag` narrows to pages with that tag.
    pub query: String,
    /// How many results to return (default 20, at most 100).
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PathArgs {
    /// Path of a document inside the vault, relative to its root, e.g. `wiki/topic.md`.
    pub path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListArgs {
    /// Only list documents under this folder, e.g. `wiki`. Omit for every document.
    pub folder: Option<String>,
}

#[derive(Clone)]
pub struct VaultServer {
    vault: PathBuf,
    pages: Arc<PageCache>,
    tool_router: ToolRouter<Self>,
}

fn bad(message: impl Into<String>) -> ErrorData {
    ErrorData::invalid_params(message.into(), None)
}

fn failed(what: &str, err: std::io::Error) -> ErrorData {
    ErrorData::internal_error(format!("could not {what}: {err}"), None)
}

impl VaultServer {
    pub fn new(vault: &Path) -> Self {
        Self {
            vault: vault.to_path_buf(),
            pages: Arc::new(PageCache::default()),
            tool_router: Self::tool_router(),
        }
    }

    /// 보관함 안의 글 문서 — 밖·숨김·글이 아닌 파일은 이유와 함께 거절
    fn inside(&self, rel: &str) -> Result<PathBuf, ErrorData> {
        let rel = rel.trim().trim_start_matches("./");
        let full = doki_vault::resolve_in_vault(&self.vault, rel)
            .ok_or_else(|| bad(format!("{rel} is not a path inside the vault")))?;
        if !doki_vault::is_text_file(rel) {
            return Err(bad(format!("{rel} is not a text document")));
        }
        Ok(full)
    }
}

#[tool_router]
impl VaultServer {
    #[tool(
        name = "search",
        annotations(read_only_hint = true, open_world_hint = false),
        description = "Search the user's Doki vault (personal wiki and notes) by keywords. Returns matching documents with a path, title and snippet, best first."
    )]
    fn search(&self, Parameters(args): Parameters<SearchArgs>) -> Result<String, ErrorData> {
        if args.query.trim().is_empty() {
            return Err(bad("query is empty"));
        }
        let docs = doki_wiki::list_docs(&self.pages, &self.vault)
            .map_err(|e| failed("list the vault", e))?;
        let pages: Vec<_> = docs.into_iter().map(|d| d.page).collect();
        let limit = args
            .limit
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n > 0)
            .unwrap_or(DEFAULT_LIMIT)
            .min(MAX_LIMIT);
        let hits = doki_wiki::search_vault(&pages, &args.query, Some(limit));
        let out: Vec<_> = hits
            .into_iter()
            .map(|h| json!({ "path": h.rel, "title": h.title, "snippet": h.snippet }))
            .collect();
        Ok(serde_json::Value::Array(out).to_string())
    }

    #[tool(
        name = "read_document",
        annotations(read_only_hint = true, open_world_hint = false),
        description = "Read one document of the user's Doki vault in full (markdown with its properties). Use a path from search or list_documents."
    )]
    fn read_document(&self, Parameters(args): Parameters<PathArgs>) -> Result<String, ErrorData> {
        let full = self.inside(&args.path)?;
        let meta =
            std::fs::metadata(&full).map_err(|_| bad(format!("{} does not exist", args.path)))?;
        if !meta.is_file() {
            return Err(bad(format!("{} is not a file", args.path)));
        }
        if meta.len() > MAX_READ_BYTES {
            return Err(bad(format!(
                "{} is larger than {} MB",
                args.path,
                MAX_READ_BYTES / 1024 / 1024
            )));
        }
        let bytes = std::fs::read(&full).map_err(|e| failed("read the document", e))?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    #[tool(
        name = "backlinks",
        annotations(read_only_hint = true, open_world_hint = false),
        description = "List the documents of the user's Doki vault that link to the given document with [[wiki links]]."
    )]
    fn backlinks(&self, Parameters(args): Parameters<PathArgs>) -> Result<String, ErrorData> {
        let rel = args.path.trim().trim_start_matches("./").to_string();
        self.inside(&rel)?;
        let pages = doki_wiki::list_graph_pages(&self.pages, &self.vault)
            .map_err(|e| failed("list the vault", e))?;
        let index: Vec<PageRef> = pages
            .iter()
            .map(|p| PageRef {
                rel: p.rel.clone(),
                slug: p.slug.clone(),
            })
            .collect();
        let resolver = LinkResolver::new(&index);
        let from: Vec<&str> = pages
            .iter()
            .filter(|p| p.rel != rel)
            .filter(|p| {
                p.links
                    .iter()
                    .any(|l| resolver.resolve(&l.target) == Some(rel.as_str()))
            })
            .map(|p| p.rel.as_str())
            .collect();
        Ok(json!(from).to_string())
    }

    #[tool(
        name = "list_documents",
        annotations(read_only_hint = true, open_world_hint = false),
        description = "List the documents of the user's Doki vault (path and title), optionally under one folder."
    )]
    fn list_documents(&self, Parameters(args): Parameters<ListArgs>) -> Result<String, ErrorData> {
        let docs = doki_wiki::list_docs(&self.pages, &self.vault)
            .map_err(|e| failed("list the vault", e))?;
        let folder = args
            .folder
            .map(|f| f.trim().trim_matches('/').to_string())
            .filter(|f| !f.is_empty());
        let out: Vec<_> = docs
            .into_iter()
            .filter(|d| {
                folder
                    .as_ref()
                    .is_none_or(|f| d.page.rel.starts_with(&format!("{f}/")))
            })
            .map(|d| json!({ "path": d.page.rel, "title": d.page.title }))
            .collect();
        Ok(serde_json::Value::Array(out).to_string())
    }
}

// 보관함마다 따로 등록되니 지시문에 보관함 이름을 실어 AI 가 어느 보관함인지 고르게 한다
#[tool_handler(router = self.tool_router)]
impl ServerHandler for VaultServer {
    fn get_info(&self) -> rmcp::model::ServerConfig {
        let name = self
            .vault
            .file_name()
            .map_or_else(|| self.vault.to_string_lossy(), |n| n.to_string_lossy());
        rmcp::model::ServerConfig::new(
            rmcp::model::ServerCapabilities::builder()
                .enable_tools()
                .build(),
        )
        .with_server_info(rmcp::model::Implementation::new(
            "doki",
            env!("CARGO_PKG_VERSION"),
        ))
        .with_instructions(format!(
            "Read-only access to the user's Doki vault \"{name}\": a personal wiki and notes in markdown. Search first, then read documents by path."
        ))
    }
}
