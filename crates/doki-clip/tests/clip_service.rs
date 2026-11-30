//! 자료 넣기 대조(AC-23) — 옛 판 `clip-service.ts` 와 같은 보관 경로·글을 내는지 TS 가 만든 기대값
//! (`fixtures/clip-parity.json`, `src/main/clip/clip-parity.test.ts` 가 `DOKI_PARITY_WRITE=1` 로 다시 쓴다)과 견준다.
//! 문서 본문은 코퍼스 대조(corpus.rs)가 보고 여기서는 이름·frontmatter 만, 웹 페이지 본문은 글 유사도 0.95 이상.
//! 그리고 바깥 주소가 안쪽 주소로 넘어가는 것·거대한 파일·거대한 페이지를 막는지.
//! ui-hangul-ignore: 테스트 — 기대값의 글
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{IpAddr, Ipv6Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::time::Duration;

use doki_clip::fetch::{Page, PageFailure, PageLimits, fetch_page, is_inside, starts_inside};
use doki_clip::service::{
    ClipOutcome, ClipRefusal, ClipTime, add_file, add_url, add_url_judged, slug_of, yaml_scalar,
};
use serde_json::Value;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn expected() -> Value {
    let text = fs::read_to_string(root().join("tests/fixtures/clip-parity.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn at(fx: &Value) -> ClipTime {
    ClipTime(fx["at"].as_str().unwrap().parse().unwrap())
}

/// 거절 종류 → TS 기대값의 사전 키
fn key(reason: &ClipRefusal) -> String {
    match reason {
        ClipRefusal::OldFormat { ext } => match ext.as_str() {
            ".xls" => "oldXls".into(),
            ".doc" => "oldDoc".into(),
            _ => "oldPpt".into(),
        },
        ClipRefusal::Unsupported { ext } => format!("unsupported:{ext}"),
        ClipRefusal::Damaged { doc } => {
            format!(
                "damaged:{}",
                serde_json::to_value(doc).unwrap().as_str().unwrap()
            )
        }
        other => {
            let kind = serde_json::to_value(other).unwrap()["kind"]
                .as_str()
                .unwrap()
                .to_string();
            // kebab → camel (`pdf-unreadable` → `pdfUnreadable`)
            let mut out = String::new();
            let mut upper = false;
            for c in kind.chars() {
                if c == '-' {
                    upper = true;
                } else if upper {
                    out.extend(c.to_uppercase());
                    upper = false;
                } else {
                    out.push(c);
                }
            }
            out
        }
    }
}

fn snap(vault: &Path, outcome: &ClipOutcome) -> Value {
    match outcome {
        ClipOutcome::Added { path } => {
            let rel = Path::new(path).strip_prefix(vault).unwrap();
            serde_json::json!({
                "name": rel.to_string_lossy().replace('\\', "/"),
                "content": fs::read_to_string(path).unwrap(),
            })
        }
        ClipOutcome::Refused { reason } => serde_json::json!({ "refused": key(reason) }),
    }
}

/// 문서 본문은 빼고 frontmatter 까지
fn head_only(mut value: Value) -> Value {
    if let Some(content) = value.get("content").and_then(Value::as_str) {
        let head = content.split("\n---\n").next().unwrap().to_string();
        value["content"] = Value::String(head);
    }
    value
}

#[test]
fn frontmatter_values_and_name_pieces_match_the_old_app() {
    let fx = expected();
    for case in fx["yaml"].as_array().unwrap() {
        let input = case[0].as_str().unwrap();
        assert_eq!(yaml_scalar(input), case[1].as_str().unwrap(), "{input:?}");
    }
    for case in fx["slug"].as_array().unwrap() {
        let (title, fallback) = (case[0].as_str().unwrap(), case[1].as_str().unwrap());
        assert_eq!(
            slug_of(title, fallback),
            case[2].as_str().unwrap(),
            "{title:?}"
        );
    }
}

#[test]
fn files_land_where_the_old_app_put_them_with_the_same_text() {
    let fx = expected();
    let tmp = tempfile::tempdir().unwrap();
    let inputs = tmp.path().join("inputs");
    let vault = tmp.path().join("vault");
    fs::create_dir_all(&inputs).unwrap();
    fs::create_dir_all(&vault).unwrap();
    let vault = fs::canonicalize(&vault).unwrap();
    let inline: std::collections::HashMap<&str, &str> = [
        ("Meeting notes: Q3 #1.txt", "first line\nsecond line\n"),
        ("true.txt", "yes\n"),
        ("123.txt", "number title\n"),
        ("empty.txt", ""),
        ("dup.txt", "one\n"),
        ("plain.md", "# Plain\n\nbody\n"),
        ("노트.markdown", "# 노트\n"),
        (".hidden.md", "hidden\n"),
        ("old.xls", "x"),
        ("old.DOC", "x"),
        ("image.png", "x"),
        ("noext", "x"),
        ("broken.docx", "not a zip"),
        ("broken.pdf", "not a pdf"),
        ("broken.hwp", "not cfb"),
        ("broken.xlsx", "not a zip"),
    ]
    .into_iter()
    .collect();
    let corpus = root().join("../../test/fixtures/corpus");
    for case in fx["files"].as_array().unwrap() {
        let input = case["input"].as_str().unwrap();
        let src = if let Some(name) = input.strip_prefix("corpus/") {
            let to = inputs.join(name);
            fs::copy(corpus.join(name), &to).unwrap();
            to
        } else {
            let to = inputs.join(input);
            if let Some(body) = inline.get(input)
                && !to.exists()
            {
                fs::write(&to, body).unwrap();
            }
            to
        };
        let got = snap(&vault, &add_file(&vault, &src, at(&fx)));
        let want = case["result"].clone();
        if input.starts_with("corpus/") {
            assert_eq!(head_only(got), want, "{input}");
        } else {
            assert_eq!(got, want, "{input}");
        }
    }
}

/// 한 요청에 한 응답 — 경로마다 정해 둔 답을 낸다
/// 경로 → (상태, 헤더, 본문)
type Route = fn(&str) -> (u16, Vec<(String, String)>, Vec<u8>);

fn serve(routes: Route) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut first = String::new();
                if reader.read_line(&mut first).is_err() {
                    return;
                }
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                }
                let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
                let (status, headers, body) = routes(&path);
                let mut stream = stream;
                let mut head = format!(
                    "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n",
                    body.len()
                );
                for (k, v) in headers {
                    head.push_str(&format!("{k}: {v}\r\n"));
                }
                head.push_str("\r\n");
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            });
        }
    });
    base
}

fn parity_routes(path: &str) -> (u16, Vec<(String, String)>, Vec<u8>) {
    let ct = |v: &str| vec![("content-type".to_string(), v.to_string())];
    if let Some(n) = path.strip_prefix("/loop") {
        let next = n.parse::<u32>().unwrap_or(0) + 1;
        return (
            302,
            vec![("location".into(), format!("/loop{next}"))],
            Vec::new(),
        );
    }
    match path {
        "/article" => {
            let html = fs::read(root().join("../../test/fixtures/corpus/garden.html")).unwrap();
            (200, ct("text/html; charset=utf-8"), html)
        }
        "/plain" => (200, ct("text/plain"), "그냥 글\n둘째 줄\n".into()),
        "/notes.md" => (200, ct("text/markdown"), "# 메모\n\n- 하나\n".into()),
        "/image" => (200, ct("image/png"), b"png".to_vec()),
        "/none" => (200, Vec::new(), b"x".to_vec()),
        "/missing" => (404, ct("text/html"), b"nope".to_vec()),
        "/moved" => (302, vec![("location".into(), "/plain".into())], Vec::new()),
        _ => (404, Vec::new(), Vec::new()),
    }
}

/// markdown 표기를 덜고 공백을 접은 글
fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(c, '#' | '*' | '_' | '|' | '-' | '>' | '`'))
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn pages_land_where_the_old_app_put_them_with_the_same_text() {
    let fx = expected();
    let base = serve(parity_routes);
    let tmp = tempfile::tempdir().unwrap();
    let vault = fs::canonicalize(tmp.path()).unwrap();
    for case in fx["urls"].as_array().unwrap() {
        let path = case["path"].as_str().unwrap();
        let url = if path.starts_with('/') {
            format!("{base}{path}")
        } else {
            path.to_string()
        };
        let mut got = snap(&vault, &add_url(&vault, &url, at(&fx)));
        if let Some(content) = got.get("content").and_then(Value::as_str) {
            got["content"] = Value::String(content.replace(&base, "http://SERVER"));
        }
        let want = &case["result"];
        if path == "/article" {
            // 본문은 turndown 대신 htmd — 같은 글이 표기만 다르다
            assert_eq!(got["name"], want["name"]);
            let (got, want) = (
                got["content"].as_str().unwrap(),
                want["content"].as_str().unwrap(),
            );
            let head = |t: &str| t.split("\n---\n").next().unwrap().to_string();
            assert_eq!(head(got), head(want));
            let similarity = strsim::normalized_levenshtein(&plain(got), &plain(want));
            assert!(similarity >= 0.95, "article similarity {similarity}");
        } else {
            assert_eq!(&got, want, "{path}");
        }
    }
}

fn refusal(outcome: ClipOutcome) -> ClipRefusal {
    match outcome {
        ClipOutcome::Refused { reason } => reason,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn limits(refuse: Option<fn(IpAddr) -> bool>) -> PageLimits {
    PageLimits {
        silence: Duration::from_secs(5),
        max_bytes: 1024,
        refuse,
        trust_start: false,
    }
}

#[test]
fn a_page_that_bounces_to_an_inside_address_is_refused_before_connecting() {
    fn routes(path: &str) -> (u16, Vec<(String, String)>, Vec<u8>) {
        match path {
            // 바깥에서 왔다고 치는 첫 주소가 이 컴퓨터(IPv6 루프백)로 넘긴다
            "/bounce" => (
                302,
                vec![("location".into(), "http://[::1]:9/secret".into())],
                Vec::new(),
            ),
            "/named" => (302, vec![("location".into(), "/secret".into())], Vec::new()),
            _ => (
                200,
                vec![("content-type".into(), "text/plain".into())],
                b"secret".to_vec(),
            ),
        }
    }
    let base = serve(routes);
    let url = |p: &str| url::Url::parse(&format!("{base}{p}")).unwrap();
    // 시험 서버(127.0.0.1)는 연결하게 두고 IPv6 루프백만 막는다
    let only_v6_loopback: fn(IpAddr) -> bool = |ip| ip == IpAddr::V6(Ipv6Addr::LOCALHOST);
    let page = fetch_page(&url("/bounce"), &limits(Some(only_v6_loopback)));
    assert!(
        matches!(
            page,
            Page::Failed {
                failure: PageFailure::Inside,
                ..
            }
        ),
        "{page:?}"
    );
    // 이름으로 넘어가도 푼 주소로 막는다 — localhost 는 루프백으로 풀린다
    let port = url("/").port().unwrap();
    let named = url::Url::parse(&format!("http://localhost:{port}/secret")).unwrap();
    let page = fetch_page(&named, &limits(Some(is_inside)));
    assert!(
        matches!(
            page,
            Page::Failed {
                failure: PageFailure::Inside,
                ..
            }
        ),
        "{page:?}"
    );
    // 막지 않으면 같은 길로 읽힌다 — 막은 것이 이 검사 때문임을 보인다
    let page = fetch_page(&url("/named"), &limits(None));
    assert!(
        matches!(page, Page::Fetched { status: 200, .. }),
        "{page:?}"
    );
    // 자료 넣기는 바깥 주소에서 시작하면 막고, 사내 주소를 직접 넣으면 옛 판처럼 읽는다
    assert!(!starts_inside(
        &url::Url::parse("http://93.184.216.34/").unwrap(),
        is_inside
    ));
    assert!(starts_inside(&url("/"), is_inside));

    // 자료 넣기 전체 길 — 바깥(시험 서버)에서 시작해 안쪽으로 넘어가면 연결 전에 거절, 파일도 남지 않는다
    let tmp = tempfile::tempdir().unwrap();
    let vault = fs::canonicalize(tmp.path()).unwrap();
    assert_eq!(
        refusal(add_url_judged(
            &vault,
            url("/bounce").as_str(),
            ClipTime::now(),
            only_v6_loopback
        )),
        ClipRefusal::Inside
    );
    assert!(!vault.join("Clippings").exists());

    // 사내 주소(시험 서버)를 직접 넣으면 그 호스트 안의 넘김은 읽지만, 다른 안쪽 호스트로 튀면 막는다
    assert_eq!(
        refusal(add_url(&vault, url("/bounce").as_str(), ClipTime::now())),
        ClipRefusal::Inside
    );
    assert!(matches!(
        add_url(&vault, url("/named").as_str(), ClipTime::now()),
        ClipOutcome::Added { .. }
    ));
    let trusted = PageLimits {
        trust_start: true,
        ..limits(Some(is_inside))
    };
    assert!(matches!(
        fetch_page(&url("/bounce"), &trusted),
        Page::Failed {
            failure: PageFailure::Inside,
            ..
        }
    ));
    // 바깥 주소가 섞여 풀리는 이름은 안쪽 시작으로 치지 않는다
    // (localhost 는 ::1·127.0.0.1 로 풀린다 — IPv6 루프백만 안쪽으로 치면 섞인 이름이다)
    let named = url::Url::parse(&format!("http://localhost:{port}/")).unwrap();
    assert!(!starts_inside(&named, only_v6_loopback));
}

#[test]
fn huge_files_and_pages_are_refused_without_reading_them_whole() {
    let tmp = tempfile::tempdir().unwrap();
    let vault = fs::canonicalize(tmp.path()).unwrap();
    // 200MB 를 넘는 성긴 파일 — 읽었다면 시간이 걸리고 디스크를 쓴다. 글(.txt)은 변환기 상한을 거치지 않아
    // 크기 검사 하나만 막는다
    for name in ["big.pdf", "big.txt"] {
        let big = vault.join(name);
        let file = fs::File::create(&big).unwrap();
        file.set_len(200 * 1024 * 1024 + 1).unwrap();
        drop(file);
        assert_eq!(
            refusal(add_file(&vault, &big, ClipTime::now())),
            ClipRefusal::TooBig,
            "{name}"
        );
    }
    fn routes(_: &str) -> (u16, Vec<(String, String)>, Vec<u8>) {
        (
            200,
            vec![("content-type".into(), "text/plain".into())],
            vec![b'a'; 10 * 1024 * 1024 + 1],
        )
    }
    let base = serve(routes);
    assert_eq!(
        refusal(add_url(&vault, &format!("{base}/huge"), ClipTime::now())),
        ClipRefusal::PageTooBig { megabytes: 10 }
    );
    assert!(
        !vault.join("Clippings").exists()
            || fs::read_dir(vault.join("Clippings")).unwrap().count() == 0
    );
}
