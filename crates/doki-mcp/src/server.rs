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

use doki_launch::socket::{Reply, Request, SOCKET_ENV, request, socket_path};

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

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LaunchArgs {
    /// Id of a tool this vault declares (the tool description lists them).
    pub id: String,
    /// Optional page of that tool to open, e.g. `/apps/workbench`. Must start with `/`.
    pub path: Option<String>,
}

/// 도구 답을 이만큼만 기다린다 — 엔진의 MCP 도구 시간 상한(Codex 기본 60초)보다 짧게. 그 뒤에도 요청은
/// 이 프로세스 안에서 이어지고(연결을 쥐고 있어 Doki 가 버리지 않는다) 탭은 준비되면 열린다
const ANSWER_WAIT: std::time::Duration = std::time::Duration::from_secs(45);
/// 시험이 위 상한을 줄이는 환경 변수(밀리초)
pub const ANSWER_WAIT_ENV: &str = "DOKI_LAUNCH_ANSWER_WAIT_MS";

fn answer_wait() -> std::time::Duration {
    std::env::var(ANSWER_WAIT_ENV)
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .map_or(ANSWER_WAIT, std::time::Duration::from_millis)
}

/// 도구 설명에 싣는 항목 수 — 보관함 글이 AI 에 가는 설명을 끝없이 늘리지 못하게(나머지 id 도 launch 로 열린다)
const MAX_DESCRIBED: usize = 20;
/// 설명에 싣는 보관함 글(제목·여는 말) 한 칸의 상한
const MAX_LABEL: usize = 80;

#[derive(Clone)]
pub struct VaultServer {
    vault: PathBuf,
    pages: Arc<PageCache>,
    /// Doki 가 듣는 이 보관함의 요청 통로 — launch 도구가 쓴다
    socket: Option<PathBuf>,
    tool_router: ToolRouter<Self>,
}

/// 소켓 자리 — `DOKI_LAUNCH_SOCKET` 가 있으면 그것(Doki 채팅이 실어 준다), 없으면 이 실행 파일이 놓인
/// `<앱 데이터>/mcp/doki-mcp` 에서 앱 데이터를 얻는다(Claude·Codex 에 등록한 고정 자리)
fn launch_socket(vault: &Path) -> Option<PathBuf> {
    if let Some(socket) = std::env::var_os(SOCKET_ENV).filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(socket));
    }
    let exe = std::env::current_exe().ok()?;
    let data_dir = exe.parent()?.parent()?;
    Some(socket_path(data_dir, vault))
}

/// 보관함 글을 한 줄로 — 줄바꿈·제어 문자를 빼고 길이를 자른다(팀원이 쓴 등록부가 AI 지시문을 끼워 넣지 못하게)
fn label(text: &str) -> String {
    let flat: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let flat = flat.split_whitespace().collect::<Vec<_>>().join(" ");
    flat.chars().take(MAX_LABEL).collect()
}

/// launch 도구 설명 — 보관함이 선언한 도구 목록을 싣는다(AI 가 id 를 고른다)
fn launch_description(tools: &[doki_launch::Launcher]) -> String {
    let more = tools.len().saturating_sub(MAX_DESCRIBED);
    let mut list = tools
        .iter()
        .take(MAX_DESCRIBED)
        .map(|t| {
            let head = match &t.ask {
                Some(ask) => format!("`{}` — {} (\"{}\")", t.id, label(&t.title), label(ask)),
                None => format!("`{}` — {}", t.id, label(&t.title)),
            };
            if t.apps.is_empty() {
                return head;
            }
            let apps = t
                .apps
                .iter()
                .take(MAX_DESCRIBED)
                .map(|a| format!("`/apps/{}` {}", a.id, label(&a.title)))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{head}, apps inside it (pass as path): {apps}")
        })
        .collect::<Vec<_>>()
        .join("; ");
    if more > 0 {
        list.push_str(&format!("; and {more} more"));
    }
    format!(
        "Open a local tool this vault declares (a viewer or workbench web app) in its own Doki window. Doki asks the user before it runs vault code, starts the tool, waits for it and opens the window; if it is already running it only opens the window. Tools: {list}."
    )
}

/// AI 가 읽는 결과 글 — 화면 문장이 아니다(엔진에 돌려주는 도구 답)
fn launch_answer(reply: &Reply) -> String {
    if reply.ok {
        return format!(
            "Opened {} in a Doki window.",
            reply.url.as_deref().unwrap_or_default()
        );
    }
    let why = match reply.kind.as_deref().unwrap_or_default() {
        "declined" => "the user declined to run it",
        "unknown" => "this vault does not declare that tool id",
        "noRun" => "the vault declares no way to start it — tell the user how to start it by hand",
        "programMissing" => "the program it needs (such as node or npm) is not installed",
        "exited" => "it stopped before it was ready",
        "timeout" => "it did not become ready in time",
        "busy" => "it is already being opened",
        "otherVault" => "this vault is not the one open in Doki",
        "badPath" => "the path must start with / and stay on the tool",
        _ => "Doki could not open it",
    };
    format!(
        "Not opened: {why} ({}).",
        reply.kind.as_deref().unwrap_or("failed")
    )
}

fn bad(message: impl Into<String>) -> ErrorData {
    ErrorData::invalid_params(message.into(), None)
}

fn failed(what: &str, err: std::io::Error) -> ErrorData {
    ErrorData::internal_error(format!("could not {what}: {err}"), None)
}

impl VaultServer {
    pub fn new(vault: &Path) -> Self {
        let mut tool_router = Self::tool_router();
        // 선언한 도구가 없으면 launch 를 내놓지 않는다 — 선언 없는 보관함의 tools/list 는 그대로
        let runnable: Vec<doki_launch::Launcher> = doki_launch::load(vault)
            .unwrap_or_default()
            .into_iter()
            .filter(|t| t.run.is_some())
            .collect();
        if runnable.is_empty() {
            tool_router.remove_route("launch");
        } else if let Some(route) = tool_router.map.get_mut("launch") {
            route.attr.description = Some(launch_description(&runnable).into());
        }
        Self {
            vault: vault.to_path_buf(),
            pages: Arc::new(PageCache::default()),
            socket: launch_socket(vault),
            tool_router,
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
        let limit = args
            .limit
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n > 0)
            .unwrap_or(DEFAULT_LIMIT)
            .min(MAX_LIMIT);
        let hits = doki_wiki::search_docs(&self.pages, &self.vault, &args.query, Some(limit))
            .map_err(|e| failed("list the vault", e))?;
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

    // 보관함이 run 을 선언한 도구가 있을 때만 남는다(`VaultServer::new`) — 실행 여부는 Doki 의 확인 화면이 정한다
    #[tool(
        name = "launch",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        ),
        description = "Open a local tool this vault declares in its own Doki window."
    )]
    async fn launch(&self, Parameters(args): Parameters<LaunchArgs>) -> Result<String, ErrorData> {
        let Some(socket) = self.socket.as_ref() else {
            return Ok("Not opened: Doki's address is unknown.".into());
        };
        let req = Request {
            vault: self.vault.to_string_lossy().into_owned(),
            id: args.id.trim().to_string(),
            path: args.path,
        };
        let socket = socket.clone();
        let mut call = tokio::spawn(async move { request(&socket, &req).await });
        Ok(match tokio::time::timeout(answer_wait(), &mut call).await {
            Ok(Ok(Ok(reply))) => launch_answer(&reply),
            Ok(Ok(Err(_)) | Err(_)) => "Not opened: Doki is not running with this vault open. Ask the user to open the vault in Doki.".into(),
            // 놓아 둔 작업이 연결을 쥐고 끝까지 기다린다
            Err(_) => "Still opening: Doki is asking the user to confirm or is starting the tool, and opens its tab by itself when it is ready. Do not call launch again for it.".into(),
        })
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
            "Read-only access to the user's Doki vault \"{name}\": a personal wiki and notes in markdown. Search first, then read documents by path. The launch tool, when listed, only asks Doki to open a tool the vault declares."
        ))
    }
}
