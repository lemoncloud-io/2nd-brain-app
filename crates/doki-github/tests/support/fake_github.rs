//! 가짜 GitHub — device flow·내 계정·공개 여부·PR 을 기억하며 답하고, 받은 요청(방법·경로·인증·본문)을 남긴다.
//! doki-github 테스트와 앱 명령 테스트(`src-tauri/tests/ipc_github_sync.rs`)가 같이 쓴다. ui-hangul-ignore: 테스트
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

#[derive(Debug, Clone)]
pub struct Seen {
    pub method: String,
    pub path: String,
    pub auth: Option<String>,
    pub body: String,
}

#[derive(Default)]
pub struct FakeState {
    pub seen: Vec<Seen>,
    /// 토큰을 주기 전에 "아직" 이라고 답할 횟수
    pub pending: u32,
    pub deny: bool,
    pub token: String,
    pub public: BTreeSet<String>,
    pub pulls: BTreeMap<u64, (String, String)>,
    pub closed: BTreeSet<u64>,
    /// 내 계정에 이미 있는 저장소(`owner/name`) — 템플릿 만들기가 겹치면 422
    pub owned: BTreeSet<String>,
    /// PR 리뷰 보기 — 번호마다 PR 정보와 바뀐 파일(GitHub pulls/{n}/files 모양)
    pub reviews: BTreeMap<u64, (Value, Vec<Value>)>,
    /// 경로(쿼리 포함)까지 정해 둔 답 — 일반 길보다 먼저 본다(팀 저장소 만들기·초대·목록 시험)
    pub canned: Vec<Canned>,
}

#[derive(Debug, Clone)]
pub struct Canned {
    pub method: String,
    pub path: String,
    pub status: u16,
    pub body: Value,
    pub headers: Vec<(String, String)>,
}

#[derive(Clone)]
pub struct FakeGithub {
    pub base: String,
    pub state: Arc<Mutex<FakeState>>,
}

impl FakeGithub {
    pub fn start(token: &str) -> Self {
        let state = Arc::new(Mutex::new(FakeState {
            token: token.into(),
            ..FakeState::default()
        }));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let shared = Arc::clone(&state);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let shared = Arc::clone(&shared);
                std::thread::spawn(move || serve_one(stream, &shared));
            }
        });
        Self { base, state }
    }

    pub fn seen(&self, method: &str, path: &str) -> Vec<Seen> {
        self.state
            .lock()
            .unwrap()
            .seen
            .iter()
            .filter(|s| s.method == method && s.path == path)
            .cloned()
            .collect()
    }

    /// 리뷰할 PR 하나를 둔다 — 목록(GET pulls)·정보(GET pulls/{n})·파일(GET pulls/{n}/files, 100개씩 쪽)
    pub fn add_review(&self, meta: Value, files: Vec<Value>) {
        let number = meta["number"].as_u64().unwrap();
        self.state
            .lock()
            .unwrap()
            .reviews
            .insert(number, (meta, files));
    }

    /// 이 방법·경로(쿼리 포함)에는 이 답을 준다 — 같은 경로를 다시 정하면 새 답이 이긴다
    pub fn reply(&self, method: &str, path: &str, status: u16, body: Value) {
        self.reply_with(method, path, status, body, &[]);
    }

    pub fn reply_with(
        &self,
        method: &str,
        path: &str,
        status: u16,
        body: Value,
        headers: &[(&str, &str)],
    ) {
        let mut state = self.state.lock().unwrap();
        state
            .canned
            .retain(|c| !(c.method == method && c.path == path));
        state.canned.push(Canned {
            method: method.into(),
            path: path.into(),
            status,
            body,
            headers: headers
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect(),
        });
    }

    /// 지금까지 받은 요청 가운데 경로가 이 접두로 시작하는 것
    pub fn seen_prefix(&self, method: &str, prefix: &str) -> Vec<Seen> {
        self.state
            .lock()
            .unwrap()
            .seen
            .iter()
            .filter(|s| s.method == method && s.path.starts_with(prefix))
            .cloned()
            .collect()
    }

    pub fn set_public(&self, full: &str, public: bool) {
        let mut state = self.state.lock().unwrap();
        if public {
            state.public.insert(full.into());
        } else {
            state.public.remove(full);
        }
    }
}

fn serve_one(stream: std::net::TcpStream, shared: &Arc<Mutex<FakeState>>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut first = String::new();
    if reader.read_line(&mut first).is_err() {
        return;
    }
    let mut length = 0usize;
    let mut auth = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
            break;
        }
        if let Some((k, v)) = line.trim_end().split_once(':') {
            let v = v.trim().to_string();
            match k.to_ascii_lowercase().as_str() {
                "content-length" => length = v.parse().unwrap_or(0),
                "authorization" => auth = Some(v),
                _ => {}
            }
        }
    }
    let mut body = vec![0u8; length];
    let _ = reader.read_exact(&mut body);
    let body = String::from_utf8_lossy(&body).into_owned();
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    let (status, reply, extra) = {
        let mut state = shared.lock().unwrap();
        state.seen.push(Seen {
            method: method.clone(),
            path: path.clone(),
            auth: auth.clone(),
            body: body.clone(),
        });
        let canned = state
            .canned
            .iter()
            .find(|c| c.method == method && c.path == path)
            .cloned();
        match canned {
            Some(c) => (c.status, c.body, c.headers),
            None => {
                let (status, reply) = route(&mut state, &method, &path, auth.as_deref(), &body);
                (status, reply, Vec::new())
            }
        }
    };
    // 204 는 본문이 없다
    let text = if status == 204 {
        String::new()
    } else {
        reply.to_string()
    };
    let mut stream = stream;
    let extra: String = extra.iter().map(|(k, v)| format!("{k}: {v}\r\n")).collect();
    let head = format!(
        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\n{extra}content-length: {}\r\nconnection: close\r\n\r\n",
        text.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(text.as_bytes());
}

fn route(
    state: &mut FakeState,
    method: &str,
    path: &str,
    auth: Option<&str>,
    body: &str,
) -> (u16, Value) {
    let bearer = format!("Bearer {}", state.token);
    let authed = auth == Some(bearer.as_str());
    match (method, path) {
        ("POST", "/login/device/code") => (
            200,
            json!({
                "device_code": "dc-1",
                "user_code": "WDJB-MJHT",
                "verification_uri": "https://github.com/login/device",
                "interval": 0,
                "expires_in": 900
            }),
        ),
        ("POST", "/login/oauth/access_token") => {
            if state.pending > 0 {
                state.pending -= 1;
                return (200, json!({ "error": "authorization_pending" }));
            }
            if state.deny {
                return (200, json!({ "error": "access_denied" }));
            }
            (
                200,
                json!({ "access_token": state.token, "token_type": "bearer" }),
            )
        }
        ("GET", "/user") if authed => (200, json!({ "login": "mina", "id": 4242 })),
        ("GET", "/user") => (401, json!({ "message": "Bad credentials" })),
        _ => repos(state, method, path, authed, body),
    }
}

fn repos(
    state: &mut FakeState,
    method: &str,
    path: &str,
    authed: bool,
    body: &str,
) -> (u16, Value) {
    let Some(rest) = path.strip_prefix("/repos/") else {
        return (404, json!({ "message": "Not Found" }));
    };
    let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
    let page: usize = query
        .split('&')
        .find_map(|kv| kv.strip_prefix("page="))
        .and_then(|p| p.parse().ok())
        .unwrap_or(1);
    let segments: Vec<&str> = rest.split('/').collect();
    let full = format!("{}/{}", segments[0], segments.get(1).unwrap_or(&""));
    match (method, &segments[2..]) {
        // 공개 여부는 토큰 없이 묻는다
        ("GET", []) if !authed => {
            if state.public.contains(&full) {
                (200, json!({ "full_name": full, "private": false }))
            } else {
                (404, json!({ "message": "Not Found" }))
            }
        }
        ("POST", ["pulls"]) if authed => {
            let input: Value = serde_json::from_str(body).unwrap_or(Value::Null);
            let head = input["head"].as_str().unwrap_or("").to_string();
            if state.pulls.values().any(|(h, _)| *h == head) {
                return (
                    422,
                    json!({ "message": "Validation Failed", "errors": [{ "message": "A pull request already exists" }] }),
                );
            }
            let number = state.pulls.len() as u64 + 1;
            let url = format!("https://github.com/{full}/pull/{number}");
            state.pulls.insert(number, (head, url.clone()));
            (201, json!({ "number": number, "html_url": url }))
        }
        // 템플릿으로 만들기 — 이름이 겹치면 422, 아니면 그 이름으로 생긴다
        ("POST", ["generate"]) if authed => {
            let input: Value = serde_json::from_str(body).unwrap_or(Value::Null);
            let made = format!(
                "{}/{}",
                input["owner"].as_str().unwrap_or(""),
                input["name"].as_str().unwrap_or("")
            );
            if !state.owned.insert(made.clone()) {
                return (
                    422,
                    json!({ "message": "Unprocessable Entity", "errors": [{ "message": "Name already exists on this account" }] }),
                );
            }
            (
                201,
                json!({ "full_name": made, "private": input["private"] }),
            )
        }
        ("PATCH", ["pulls", n]) if authed => {
            let number: u64 = n.parse().unwrap_or(0);
            if !state.pulls.contains_key(&number) {
                return (404, json!({ "message": "Not Found" }));
            }
            let input: Value = serde_json::from_str(body).unwrap_or(Value::Null);
            if input["state"] == "closed" {
                state.closed.insert(number);
            }
            (200, json!({ "number": number, "state": input["state"] }))
        }
        ("GET", ["pulls"]) if authed => (
            200,
            Value::Array(
                state
                    .reviews
                    .values()
                    .map(|(meta, _)| meta.clone())
                    .collect(),
            ),
        ),
        ("GET", ["pulls", n, "files"]) if authed => {
            let number: u64 = n.parse().unwrap_or(0);
            match state.reviews.get(&number) {
                Some((_, files)) => {
                    let start = (page.max(1) - 1) * 100;
                    (
                        200,
                        Value::Array(files.iter().skip(start).take(100).cloned().collect()),
                    )
                }
                None => (404, json!({ "message": "Not Found" })),
            }
        }
        ("GET", ["pulls", n]) if authed && state.reviews.contains_key(&n.parse().unwrap_or(0)) => {
            (200, state.reviews[&n.parse::<u64>().unwrap()].0.clone())
        }
        ("GET", ["pulls", n]) if authed => {
            let number: u64 = n.parse().unwrap_or(0);
            match state.pulls.get(&number) {
                Some(_) => {
                    let open = !state.closed.contains(&number);
                    (
                        200,
                        json!({ "number": number, "state": if open { "open" } else { "closed" } }),
                    )
                }
                None => (404, json!({ "message": "Not Found" })),
            }
        }
        _ if !authed => (401, json!({ "message": "Requires authentication" })),
        _ => (404, json!({ "message": "Not Found" })),
    }
}
