//! 실 webview 스모크 — 묶은 렌더러(dist-web)를 실제 창에 띄우고 페이지 안에서 window.api 를 불러 본다.
//! mock runtime 이 못 보는 것: CSP 가 IPC 를 막는가, 부팅 스크립트가 첫 페인트 전에 심기는가, 어댑터가 실제 invoke 로 닿는가.
//!   pnpm build:web && DOKI_USER_DATA=<빈 폴더> cargo run -p doki --example real_ipc_smoke --features tauri/custom-protocol
//! 결과 JSON 한 줄을 stdout 에 쓰고, 기대와 다르면 exit 1.
//! settings.json 에 vaultDir 을 적어 두면 보관함도 본다 — 상태·트리·읽기·저장(edit: 커밋)·문서 기록과 `vault://` 글자·그림·밖 경로 403.
//! ui-hangul-ignore: 예제 주석

use std::sync::mpsc;
use std::time::{Duration, Instant};

use tauri::{Manager, RunEvent};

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
            let window = handle.get_webview_window("main").expect("main window");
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
            // handle.exit 은 이벤트 루프째 프로세스를 끝낸다 — 판정과 출력은 그 전에
            let code = if href.contains("example.com") {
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
