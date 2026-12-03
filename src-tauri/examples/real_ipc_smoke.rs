//! 실 webview 스모크 — 묶은 렌더러(dist-web)를 실제 창에 띄우고 페이지 안에서 window.api 를 불러 본다.
//! mock runtime 이 못 보는 것: CSP 가 IPC 를 막는가, 부팅 스크립트가 첫 페인트 전에 심기는가, 어댑터가 실제 invoke 로 닿는가.
//!   pnpm build:web && DOKI_USER_DATA=<빈 폴더> cargo run -p doki --example real_ipc_smoke --features tauri/custom-protocol
//! 결과 JSON 한 줄을 stdout 에 쓰고, 기대와 다르면 exit 1.
//! 웹 탭(s29)도 본다: 작은 로컬 서버의 페이지를 자식 webview 로 겹쳐 띄워 ① 앱 webview 위에 자리 잡고(PNG 캡처) ② 창 크기를 바꿔도
//! 앱 webview 가 따라가고 ③ `get_webview("main")` 으로 앱 창을 계속 찾고 ④ 웹 탭의 페이지가 앱 명령을 못 부르는 것을 확인한다.
//! settings.json 에 vaultDir 을 적어 두면 보관함도 본다 — 상태·트리·읽기·저장(edit: 커밋)·문서 기록과 `vault://` 글자·그림·밖 경로 403.
//! ui-hangul-ignore: 예제 주석

use std::sync::mpsc;
use std::time::{Duration, Instant};

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

use tauri::{LogicalSize, Manager, RunEvent};

const PROBE: &str = r#"(async () => {
  try {
    const api = window.api;
    const out = { boot: window.__DOKI_BOOT__ ?? null, dark: document.documentElement.classList.contains('dark') };
    out.language = await api.getLanguage();
    out.prefs = await api.setUiPrefs({ showFileExtensions: true, showChatMeters: false });
    out.info = await api.getAppInfo();
    const status = await api.getVaultStatus();
    if (status.vaultDir) {
      const origin = window.__DOKI_BOOT__.vaultOrigin;
      const v = { status };
      const tree = await api.listVaultTree();
      v.tree = Array.isArray(tree) ? tree.map((e) => e.rel).sort() : tree;
      const page = await api.readWikiPage('wiki/INDEX.md');
      v.links = page.page ? page.page.links.map((l) => l.target) : page;
      v.saved = await api.writeWikiPage('wiki/INDEX.md', page.text + '\n- smoke\n', page.hash);
      const history = await api.docHistory('wiki/INDEX.md');
      v.history = history.versions ? history.versions.map((x) => x.kind) : history;
      v.restored = history.versions ? await api.docAt('wiki/INDEX.md', history.versions[1].rev) : null;
      const hits = await api.searchWiki('smoke');
      v.search = Array.isArray(hits) ? hits.map((h) => h.rel) : hits;
      const pages = await api.listWikiPages();
      v.pages = Array.isArray(pages) ? pages.map((p) => p.rel) : pages;
      v.docs = await api.listVaultDocs();
      v.tags = await api.listTags();
      const step = async (name, run) => { try { return await run(); } catch (e) { return name + ': ' + String(e); } };
      v.origin = origin;
      v.fetched = await step('fetch', async () => {
        const res = await fetch(origin + '/wiki/INDEX.md');
        return { status: res.status, type: res.headers.get('content-type'), text: await res.text() };
      });
      v.outside = await step('outside', async () => (await fetch(origin + '/..%2F..%2Fetc%2Fpasswd')).status);
      v.image = await new Promise((done) => {
        const img = new Image();
        img.onload = () => done(img.naturalWidth);
        img.onerror = () => done('error');
        img.src = origin + '/wiki/dot.png';
      });
      out.vault = v;
    }
    window.__smoke = JSON.stringify(out);
  } catch (e) {
    window.__smoke = JSON.stringify({ error: String(e && e.stack || e) });
  }
})(); 'started'"#;

fn main() {
    let app = doki_lib::app_builder()
        .build(tauri::generate_context!())
        .expect("build app");
    let mut started = false;
    app.run(move |handle, event| {
        if !matches!(event, RunEvent::Ready) || started {
            return;
        }
        started = true;
        let handle = handle.clone();
        std::thread::spawn(move || {
            // 웹 탭이 붙으면 get_webview_window("main") 은 None 이 된다 — 앱 webview 를 이름으로 찾는다
            let window = handle.get_webview("main").expect("main webview");
            std::thread::sleep(Duration::from_secs(3));
            window.eval(PROBE).expect("eval probe");
            let deadline = Instant::now() + Duration::from_secs(15);
            let result = loop {
                let (otx, orx) = mpsc::channel();
                window
                    .eval_with_callback("window.__smoke ?? null", move |out| {
                        let _ = otx.send(out);
                    })
                    .expect("eval poll");
                if let Ok(out) = orx.recv_timeout(Duration::from_secs(2))
                    && out != "null"
                {
                    break out;
                }
                if Instant::now() > deadline {
                    break "\"timeout\"".into();
                }
                std::thread::sleep(Duration::from_millis(300));
            };
            // 링크가 앱 창을 외부 페이지로 바꾸지 못한다 — 이동을 시도한 뒤에도 앱 주소에 있어야 한다
            window
                .eval("window.location.assign('https://example.com/')")
                .expect("eval navigate");
            std::thread::sleep(Duration::from_millis(1500));
            let (htx, hrx) = mpsc::channel();
            window
                .eval_with_callback("location.href", move |out| {
                    let _ = htx.send(out);
                })
                .expect("eval href");
            let href = hrx.recv_timeout(Duration::from_secs(5)).unwrap_or_default();
            println!("after navigation attempt: {href}");
            let web = web_tab_probe(&handle);
            println!("web tab: {web}");
            // handle.exit 은 이벤트 루프째 프로세스를 끝낸다 — 판정과 출력은 그 전에
            let code = if href.contains("example.com") || web["ok"] != true {
                1
            } else {
                report(&result)
            };
            handle.exit(code);
        });
    });
}

fn report(raw: &str) -> i32 {
    // eval_with_callback 은 값을 JSON 으로 한 번 더 싼다 — 문자열이면 한 꺼풀 벗긴다
    let report: serde_json::Value = serde_json::from_str::<String>(raw)
        .ok()
        .and_then(|inner| serde_json::from_str(&inner).ok())
        .unwrap_or_else(|| serde_json::Value::String(raw.to_string()));
    println!("{report}");
    let mut ok = report.get("error").is_none() && report.get("language").is_some();
    if let Some(vault) = report.get("vault") {
        ok &= vault["saved"]["ok"] == true
            && vault["history"].as_array().is_some_and(|h| h.len() >= 2)
            && vault["search"][0] == "wiki/INDEX.md"
            && vault["pages"]
                .as_array()
                .is_some_and(|p| p.iter().any(|r| r == "wiki/INDEX.md"))
            && vault["docs"].is_array()
            && vault["tags"].is_array()
            && vault["restored"]["text"]
                .as_str()
                .is_some_and(|t| !t.contains("- smoke"))
            && vault["fetched"]["status"] == 200
            && vault["fetched"]["text"]
                .as_str()
                .is_some_and(|t| t.ends_with("- smoke\n"))
            && vault["outside"] == 403
            && vault["image"] == 1;
    }
    if ok { 0 } else { 1 }
}

/// 폭·높이(논리 px)
type Size2 = (f64, f64);

/// 한 번 묻는 글 서버 — 제목이 있는 페이지
fn page_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 && line != "\r\n" {
                line.clear();
            }
            let body = "<!doctype html><title>smoke tab</title><body style='background:#fc0'><h1>web tab</h1>";
            let mut stream = stream;
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    base
}

/// 페이지 안의 JS 값(JSON) — 원격 페이지에 IPC 를 열지 않고 앱이 직접 읽는다
fn eval_in(view: &tauri::Webview, js: &str) -> Option<serde_json::Value> {
    let (tx, rx) = mpsc::channel();
    view.eval_with_callback(js, move |out| {
        let _ = tx.send(out);
    })
    .ok()?;
    serde_json::from_str(&rx.recv_timeout(Duration::from_secs(5)).ok()?).ok()
}

/// 웹 탭 하나를 띄워 네 가지를 본다(위 머리말)
fn web_tab_probe(handle: &tauri::AppHandle) -> serde_json::Value {
    use serde_json::json;
    let state = handle.state::<doki_lib::AppState>();
    let base = page_server();
    // 렌더러처럼 자리가 만들기보다 먼저 온다
    state.web().set_bounds(
        "smoke",
        Some(doki_web::policy::Rect {
            x: 240.0,
            y: 60.0,
            width: 500.0,
            height: 400.0,
        }),
        1.0,
    );
    state.web().ensure("smoke", &format!("{base}/"));
    std::thread::sleep(Duration::from_millis(1500));
    let Some(tab) = handle.get_webview("web-smoke") else {
        return json!({ "ok": false, "why": "the web tab was not made" });
    };
    let scale = tab.window().scale_factor().unwrap_or(1.0);
    let logical = |rect: tauri::Rect| {
        let at: tauri::LogicalPosition<f64> = rect.position.to_logical(scale);
        let size: tauri::LogicalSize<f64> = rect.size.to_logical(scale);
        json!([at.x, at.y, size.width, size.height])
    };
    let tab_bounds = tab.bounds().map(logical).ok();
    let title = eval_in(&tab, "document.title");
    // ① 겹쳐 보인다 — 페이지가 떴고(제목) 자리에 있고, 화면에 실제로 그려졌다(PNG)
    let png = state.web().capture("smoke");
    let drawn = png.as_ref().is_some_and(|png| doki_web::is_png(png));
    if let Some(png) = &png {
        let _ = std::fs::write("target/web-tab-smoke.png", png);
    }
    // ② 창 크기를 바꿔도 앱 webview 가 따라간다
    let window = doki_lib::window::app_window(handle).expect("app window");
    let app = handle.get_webview("main").expect("app webview");
    let size_of = |window: &tauri::Window| -> Option<(f64, f64)> {
        let inner = window.inner_size().ok()?;
        let s = window.scale_factor().ok()?;
        Some((inner.width as f64 / s, inner.height as f64 / s))
    };
    let app_size = |view: &tauri::Webview| -> Option<(f64, f64)> {
        let bounds = view.bounds().ok()?;
        let size: tauri::LogicalSize<f64> = bounds.size.to_logical(scale);
        Some((size.width, size.height))
    };
    let before = (size_of(&window), app_size(&app));
    let _ = window.set_size(LogicalSize::new(1100.0, 760.0));
    std::thread::sleep(Duration::from_millis(1200));
    let after = (size_of(&window), app_size(&app));
    let follows = |pair: &(Option<Size2>, Option<Size2>)| match pair {
        (Some(w), Some(a)) => (w.0 - a.0).abs() < 2.0 && (w.1 - a.1).abs() < 2.0,
        _ => false,
    };
    let resized = after.0 != before.0 && follows(&after);
    // ③ 앱 창을 계속 찾는다
    let found = handle.get_webview("main").is_some()
        && doki_lib::window::app_window(handle).is_some()
        && handle.get_webview_window("main").is_none();
    // ④ 웹 탭의 페이지는 앱 명령을 못 부른다
    let call = "window.__ipc = 'pending'; (async () => { try { \
        if (!window.__TAURI_INTERNALS__) { window.__ipc = 'no-ipc-bridge'; return } \
        await window.__TAURI_INTERNALS__.invoke('app_get_info', {}); window.__ipc = 'reached-the-app' \
      } catch (e) { window.__ipc = 'rejected: ' + String(e && e.message || e) } })(); 'started'";
    let _ = eval_in(&tab, call);
    std::thread::sleep(Duration::from_millis(1500));
    let ipc = eval_in(&tab, "window.__ipc").unwrap_or_default();
    let ipc_blocked = ipc
        .as_str()
        .is_some_and(|s| s.starts_with("rejected") || s == "no-ipc-bridge");
    // 앱 화면이 다시 불러와 탭을 치운 직후, 같은 탭 id 로 다시 열어도 만들어진다(webview 이름이 남아 있지 않다)
    state.web().close_all();
    state.web().ensure("smoke", &format!("{base}/"));
    let reopened = handle.get_webview("web-smoke").is_some();
    state.web().close_all();
    json!({
        "ok": title == Some(json!("smoke tab")) && drawn && resized && found && ipc_blocked && reopened,
        "reopenSameTab": reopened,
        "title": title,
        "tabBounds": tab_bounds,
        "capturedPng": drawn,
        "windowVsAppWebview": { "before": before, "after": after },
        "appWindowFound": found,
        "ipcFromWebTab": ipc
    })
}
