//! `doki-mcp` 를 실제 프로세스로 띄워 표준 입출력으로 MCP 를 말한다(AC-41) — 읽기 도구만 내놓고,
//! 검색 결과를 돌려주며, 보관함 밖 경로(`..`·절대 경로·심링크 탈출·`.git`)는 거절하는지.
//! ui-hangul-ignore: 테스트 — 보관함 문서 글자

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};

struct Mcp {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    next: u64,
}

impl Mcp {
    fn start(vault: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_doki-mcp"))
            .arg("--vault")
            .arg(vault)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("start doki-mcp");
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut mcp = Self {
            child,
            input,
            output,
            next: 1,
        };
        let init = mcp.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "doki-test", "version": "0" }
            }),
        );
        assert_eq!(init["result"]["serverInfo"]["name"], "doki", "{init}");
        // 보관함마다 따로 달리니 AI 가 고를 수 있게 지시문에 보관함 이름이 있다
        let folder = vault.file_name().unwrap().to_string_lossy();
        assert!(
            init["result"]["instructions"]
                .as_str()
                .is_some_and(|i| i.contains(folder.as_ref())),
            "{init}"
        );
        assert!(
            init["result"]["capabilities"]["tools"].is_object(),
            "{init}"
        );
        mcp.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        mcp
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.input, "{message}").unwrap();
        self.input.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let mut line = String::new();
            assert!(
                self.output.read_line(&mut line).unwrap() > 0,
                "server closed"
            );
            let message: Value = serde_json::from_str(&line).unwrap();
            if message["id"] == json!(id) {
                return message;
            }
        }
    }

    fn call(&mut self, tool: &str, args: Value) -> Value {
        self.request("tools/call", json!({ "name": tool, "arguments": args }))
    }

    /// 성공한 도구 답의 글
    fn text(&mut self, tool: &str, args: Value) -> String {
        let reply = self.call(tool, args);
        assert_ne!(reply["result"]["isError"], json!(true), "{reply}");
        reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("{reply}"))
            .to_string()
    }

    /// 거절된 도구 답 — 프로토콜 오류거나 isError 결과
    fn refused(&mut self, tool: &str, args: Value) -> String {
        let reply = self.call(tool, args);
        if let Some(message) = reply["error"]["message"].as_str() {
            return message.to_string();
        }
        assert_eq!(
            reply["result"]["isError"],
            json!(true),
            "not refused: {reply}"
        );
        reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("")
            .to_string()
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn vault() -> (tempfile::TempDir, std::path::PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let vault = root.join("vault");
    fs::create_dir_all(vault.join("wiki")).unwrap();
    fs::create_dir_all(vault.join(".git")).unwrap();
    fs::write(vault.join(".git/config"), "[core]\n").unwrap();
    fs::write(
        vault.join("wiki/garden.md"),
        "---\ntitle: 정원 가꾸기\n---\n# 정원 가꾸기\n\n토마토는 [[watering]] 이 중요하다.\n",
    )
    .unwrap();
    fs::write(
        vault.join("wiki/watering.md"),
        "# 물 주기\n\n아침에 물을 준다.\n",
    )
    .unwrap();
    fs::write(vault.join("wiki/alone.md"), "# 혼자\n\n링크 없음\n").unwrap();
    fs::write(root.join("secret.md"), "# 비밀\n\n밖의 문서\n").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("secret.md"), vault.join("wiki/escape.md")).unwrap();
    (tmp, vault)
}

#[test]
fn only_read_tools_are_offered() {
    let (_tmp, vault) = vault();
    let mut mcp = Mcp::start(&vault);
    let list = mcp.request("tools/list", json!({}));
    let mut names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    assert_eq!(
        names,
        ["backlinks", "list_documents", "read_document", "search"]
    );
}

#[test]
fn search_read_backlinks_and_list_answer_from_the_vault() {
    let (_tmp, vault) = vault();
    let mut mcp = Mcp::start(&vault);

    let hits: Value =
        serde_json::from_str(&mcp.text("search", json!({ "query": "토마토" }))).unwrap();
    assert_eq!(hits[0]["path"], "wiki/garden.md", "{hits}");
    assert_eq!(hits[0]["title"], "정원 가꾸기", "{hits}");

    let text = mcp.text("read_document", json!({ "path": "wiki/watering.md" }));
    assert_eq!(text, "# 물 주기\n\n아침에 물을 준다.\n");

    let back: Value =
        serde_json::from_str(&mcp.text("backlinks", json!({ "path": "wiki/watering.md" })))
            .unwrap();
    assert_eq!(back, json!(["wiki/garden.md"]));
    let none: Value =
        serde_json::from_str(&mcp.text("backlinks", json!({ "path": "wiki/alone.md" }))).unwrap();
    assert_eq!(none, json!([]));

    let listed: Value =
        serde_json::from_str(&mcp.text("list_documents", json!({ "folder": "wiki" }))).unwrap();
    let paths: Vec<&str> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["path"].as_str().unwrap())
        .collect();
    assert!(
        paths.contains(&"wiki/garden.md") && paths.contains(&"wiki/watering.md"),
        "{listed}"
    );
    // 밖을 가리키는 심링크 문서는 목록에도 내지 않는다 — 읽기가 거절되는 경로를 알려 주지 않게
    assert!(!paths.contains(&"wiki/escape.md"), "{listed}");
}

#[test]
fn paths_outside_the_vault_are_refused() {
    let (_tmp, vault) = vault();
    let outside = vault.parent().unwrap().join("secret.md");
    let mut mcp = Mcp::start(&vault);
    for path in [
        "../secret.md".to_string(),
        "wiki/../../secret.md".to_string(),
        outside.to_string_lossy().into_owned(),
        ".git/config".to_string(),
        #[cfg(unix)]
        "wiki/escape.md".to_string(),
    ] {
        let why = mcp.refused("read_document", json!({ "path": path }));
        assert!(!why.contains("밖의 문서"), "{path}: {why}");
        assert!(!why.is_empty(), "{path}");
        let why = mcp.refused("backlinks", json!({ "path": path }));
        assert!(!why.is_empty(), "{path}");
    }
    // 글이 아닌 파일·빈 질의도 이유와 함께
    fs::write(vault.join("wiki/photo.png"), [0x89, b'P', b'N', b'G']).unwrap();
    assert!(
        mcp.refused("read_document", json!({ "path": "wiki/photo.png" }))
            .contains("not a text document")
    );
    assert!(
        mcp.refused("search", json!({ "query": "  " }))
            .contains("empty")
    );
}
