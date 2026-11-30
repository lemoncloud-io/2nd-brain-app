//! 스파이크 D — 웹 탭을 Tauri 자식 webview 로 문서 자리 위에 겹쳐 띄워 여섯 요구를 실물로 판정하고 JSON 으로 남긴다.
//! 실행: `cargo run -p doki-web --example web_spike` — 창이 잠깐 떴다 닫힌다. 결과는 `target/web-spike/report.json` 과
//! 캡처 PNG. 판정을 기록에 옮기는 일은 사람이(스파이크 기록 § D). 원격 사이트 대신 이 프로그램이 127.0.0.1 에 띄운
//! 작은 HTTP 서버를 연다(쿠키·권한·이동·IPC 를 재는 페이지).
//! ui-hangul-ignore: 스파이크 주석

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use doki_web::{WEB_STORE_ID, deny_permission, is_web_url, png_of};
use serde_json::{Value, json};
use tauri::webview::{NewWindowResponse, PermissionKind};
use tauri::window::WindowBuilder;
use tauri::{LogicalPosition, LogicalSize, Url, Webview, WebviewBuilder, WebviewUrl, Wry};

const PAGE_WAIT: Duration = Duration::from_secs(15);

fn serve(listener: TcpListener) {
    for stream in listener.incoming().flatten() {
        std::thread::spawn(move || {
            let _ = respond(stream);
        });
    }
}

fn respond(mut stream: TcpStream) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut first = String::new();
    reader.read_line(&mut first)?;
    let mut cookie = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" {
            break;
        }
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("cookie:") {
            cookie = v.trim().to_string();
        }
    }
    let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
    let (extra, body) = page(&path, &cookie);
    let head = format!(
        "HTTP/1.1 {} \r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n",
        if path == "/redir" {
            "302 Found"
        } else {
            "200 OK"
        },
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body.as_bytes())
}

fn html(title: &str, body: &str) -> String {
    format!(
        "<!doctype html><html><head><meta charset=utf-8><title>{title}</title></head><body style='font:16px sans-serif;background:#fffbe6'><h1>{title}</h1>{body}</body></html>"
    )
}

fn page(path: &str, cookie: &str) -> (String, String) {
    let done = "document.body.dataset.done='1'";
    match path {
        "/app" => (String::new(), html("app shell", "<p>main webview — tabs overlay this</p>")),
        "/login" => (
            "Set-Cookie: sid=doki-123; Max-Age=3600; Path=/\r\n".into(),
            html("login", &format!("<p id=s>login ok</p><script>{done}</script>")),
        ),
        "/whoami" => (
            String::new(),
            html("whoami", &format!("<p id=s>cookie=[{cookie}]</p><script>{done}</script>")),
        ),
        "/perm" => (
            String::new(),
            html(
                "permissions",
                &format!(
                    "<p id=s>pending</p><script>
const out = {{}};
const within = (p) => Promise.race([p, new Promise((_, no) => setTimeout(() => no(new Error('no answer in 3s')), 3000))]);
const cap = async (c) => {{ try {{ const s = await within(navigator.mediaDevices.getUserMedia(c)); s.getTracks().forEach(t => t.stop()); return 'granted' }} catch (e) {{ return 'denied:' + (e.name === 'Error' ? e.message : e.name) }} }};
(async () => {{
  out.secure = window.isSecureContext;
  out.camera = navigator.mediaDevices ? await cap({{video:true}}) : 'unsupported';
  out.microphone = navigator.mediaDevices ? await cap({{audio:true}}) : 'unsupported';
  try {{ out.notification = typeof Notification === 'undefined' ? 'unsupported' : await within(Notification.requestPermission()) }} catch (e) {{ out.notification = 'no answer: ' + e.message }}
  try {{ out.geolocation = !navigator.geolocation ? 'unsupported' : await within(new Promise(r => navigator.geolocation.getCurrentPosition(() => r('granted'), e => r('denied:' + e.code), {{ timeout: 2000 }}))) }} catch (e) {{ out.geolocation = 'denied:' + e.message }}
  document.getElementById('s').textContent = JSON.stringify(out); {done}
}})();
</script>"
                ),
            ),
        ),
        "/nav" => (
            String::new(),
            html(
                "navigation",
                &format!(
                    "<p id=s>nav</p><script>
setTimeout(() => {{ location.href = 'doki-evil://steal' }}, 100);
setTimeout(() => {{ location.href = 'file:///etc/hosts' }}, 400);
setTimeout(() => {{ window.open('/whoami?popup') }}, 700);
setTimeout(() => {{ location.href = '/redir' }}, 900);
setTimeout(() => {{ {done} }}, 1300);
</script>"
                ),
            ),
        ),
        "/ipc" => (
            String::new(),
            html(
                "ipc",
                &format!(
                    "<p id=s>pending</p><script>
const r = {{ internals: typeof window.__TAURI_INTERNALS__ }};
const within = (p) => Promise.race([p, new Promise((_, no) => setTimeout(() => no(new Error('timeout')), 2000))]);
(async () => {{
  try {{ await within(window.__TAURI_INTERNALS__.invoke('plugin:event|emit', {{ event: 'spike', payload: 1 }})); r.emit = 'ok' }}
  catch (e) {{ r.emit = 'rejected:' + String(e && e.message || e) }}
  try {{ await within(window.__TAURI_INTERNALS__.invoke('spike_secret', {{}})); r.command = 'ok' }}
  catch (e) {{ r.command = 'rejected:' + String(e && e.message || e) }}
  document.getElementById('s').textContent = JSON.stringify(r); {done}
}})();
</script>"
                ),
            ),
        ),
        "/redir" => (
            "Location: doki-evil://redirected\r\n".into(),
            html("redirect", ""),
        ),
        "/tamper" => (
            String::new(),
            html(
                "tamper",
                &format!(
                    "<p id=s>real body</p><script>
Object.defineProperty(Element.prototype, 'outerHTML', {{ get() {{ return '<html>fake</html>' }} }});
{done}
</script>"
                ),
            ),
        ),
        _ => (String::new(), html("not found", "")),
    }
}

#[tauri::command]
fn spike_secret() -> &'static str {
    "the remote page reached an app command"
}

/// JS 식의 값(JSON) — eval_with_callback 은 원격 페이지에 IPC 를 열지 않고 앱이 직접 읽는 길이다
fn eval(webview: &Webview<Wry>, js: &str) -> Option<Value> {
    let (tx, rx) = mpsc::channel();
    webview
        .eval_with_callback(js, move |out| {
            let _ = tx.send(out);
        })
        .ok()?;
    let raw = rx.recv_timeout(Duration::from_secs(5)).ok()?;
    serde_json::from_str(&raw).ok()
}

fn wait_done(webview: &Webview<Wry>) -> bool {
    let started = Instant::now();
    while started.elapsed() < PAGE_WAIT {
        if eval(
            webview,
            "document.body && document.body.dataset.done === '1'",
        ) == Some(json!(true))
        {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

fn text_of(webview: &Webview<Wry>) -> String {
    eval(
        webview,
        "(document.getElementById('s') || {}).textContent || ''",
    )
    .and_then(|v| v.as_str().map(str::to_string))
    .unwrap_or_default()
}

type Log = Arc<Mutex<Vec<String>>>;

fn tab(
    label: &str,
    url: &str,
    store: Option<[u8; 16]>,
    navigations: &Log,
    popups: &Log,
    permissions: &Log,
) -> WebviewBuilder<Wry> {
    let (nav, pop, perm) = (
        Arc::clone(navigations),
        Arc::clone(popups),
        Arc::clone(permissions),
    );
    let tag = label.to_string();
    let builder = WebviewBuilder::new(label, WebviewUrl::External(url.parse().unwrap()))
        .on_navigation(move |target: &Url| {
            let allowed = is_web_url(target);
            nav.lock().unwrap().push(format!(
                "{tag} {target} -> {}",
                if allowed { "load" } else { "block" }
            ));
            allowed
        })
        .on_new_window(move |target, _features| {
            pop.lock().unwrap().push(target.to_string());
            NewWindowResponse::Deny
        })
        .on_permission_request(move |_webview, kind: PermissionKind| {
            perm.lock().unwrap().push(format!("{kind:?}"));
            deny_permission(kind)
        })
        .on_download(|_, _| false);
    match store {
        Some(id) => builder.profile_identifier(id),
        None => builder,
    }
}

fn main() {
    let out_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/web-spike");
    std::fs::create_dir_all(&out_dir).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || serve(listener));
    let base = format!("http://127.0.0.1:{port}");

    let context = tauri::test::mock_context::<Wry, _>(tauri::test::noop_assets());
    // 어디서 멈춰도 끝나게 — 90초 뒤 강제 종료
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(90));
        eprintln!("[web-spike] watchdog: gave up after 90s");
        std::process::exit(2);
    });
    let app = tauri::Builder::<Wry>::new()
        .invoke_handler(tauri::generate_handler![spike_secret])
        .build(context)
        .expect("tauri app");
    let handle = app.handle().clone();
    std::thread::spawn(move || {
        let report = drive(&handle, &base, &out_dir);
        let path = out_dir.join("report.json");
        std::fs::write(&path, serde_json::to_string_pretty(&report).unwrap()).unwrap();
        println!("{}", serde_json::to_string_pretty(&report).unwrap());
        println!("report: {}", path.display());
        handle.exit(0);
    });
    app.run(|_, _| {});
}

fn step(what: &str) {
    eprintln!("[web-spike] {what}");
}

fn drive(app: &tauri::AppHandle<Wry>, base: &str, out_dir: &std::path::Path) -> Value {
    step("drive start");
    let navigations: Log = Arc::default();
    let popups: Log = Arc::default();
    let permissions: Log = Arc::default();
    let mut report = BTreeMap::<String, Value>::new();

    // 앱 화면: 창 하나 + 앱 webview(창 전체). 웹 탭은 그 위 문서 자리(오른쪽 아래)에 겹친다
    let (tx, rx) = mpsc::channel();
    let app2 = app.clone();
    let base2 = base.to_string();
    app.run_on_main_thread(move || {
        let window = WindowBuilder::new(&app2, "main")
            .title("doki web spike")
            .inner_size(1000.0, 700.0)
            .build();
        let _ = tx.send(window.map(|w| (w, base2)));
    })
    .unwrap();
    let (window, _) = rx.recv().unwrap().expect("main window");
    step("window built");
    let shell = window
        .add_child(
            WebviewBuilder::new(
                "shell",
                WebviewUrl::External(format!("{base}/app").parse().unwrap()),
            ),
            LogicalPosition::new(0.0, 0.0),
            LogicalSize::new(1000.0, 700.0),
        )
        .expect("shell webview");
    step("shell added");

    // 웹 탭 셋 — 둘은 웹 탭 저장 구역을 같이 쓰고, 하나는 다른 구역(앱 화면과 섞이지 않는지 보는 대조군)
    let at = LogicalPosition::new(240.0, 60.0);
    let size = LogicalSize::new(740.0, 620.0);
    let login = window
        .add_child(
            tab(
                "tab-login",
                &format!("{base}/login"),
                Some(WEB_STORE_ID),
                &navigations,
                &popups,
                &permissions,
            ),
            at,
            size,
        )
        .expect("tab");
    step("login tab added");
    let overlay_ok = wait_done(&login);
    step(&format!("login loaded={overlay_ok}"));
    let bounds = login.position().ok().zip(login.size().ok()).map(|(p, s)| {
        let scale = window.scale_factor().unwrap_or(1.0);
        json!({ "x": p.x as f64 / scale, "y": p.y as f64 / scale, "w": s.width as f64 / scale, "h": s.height as f64 / scale })
    });
    let hidden = login.hide().is_ok() && login.show().is_ok();
    report.insert(
        "web-overlay".into(),
        json!({ "child_webview_created": true, "loaded": overlay_ok, "bounds": bounds, "hide_show": hidden,
                "shell_still_loaded": wait_done(&shell) || eval(&shell, "document.title") == Some(json!("app shell")) }),
    );

    let same = window
        .add_child(
            tab(
                "tab-same-store",
                &format!("{base}/whoami"),
                Some(WEB_STORE_ID),
                &navigations,
                &popups,
                &permissions,
            ),
            at,
            size,
        )
        .expect("tab");
    wait_done(&same);
    let other = window
        .add_child(
            tab(
                "tab-other-store",
                &format!("{base}/whoami"),
                Some(*b"doki-web-control"),
                &navigations,
                &popups,
                &permissions,
            ),
            at,
            size,
        )
        .expect("tab");
    wait_done(&other);
    let shell_cookie = eval(&shell, "document.cookie");
    report.insert(
        "web-session".into(),
        json!({ "same_store_tab": text_of(&same), "other_store_tab": text_of(&other), "app_shell_document_cookie": shell_cookie }),
    );

    let perm = window
        .add_child(
            tab(
                "tab-perm",
                &format!("{base}/perm"),
                Some(WEB_STORE_ID),
                &navigations,
                &popups,
                &permissions,
            ),
            at,
            size,
        )
        .expect("tab");
    wait_done(&perm);
    report.insert(
        "web-permission".into(),
        json!({ "page_saw": text_of(&perm), "handler_saw": *permissions.lock().unwrap(),
                "probe": eval(&perm, "JSON.stringify({ out: typeof out === 'undefined' ? null : out, mediaDevices: !!navigator.mediaDevices, notification: typeof Notification, geolocation: !!navigator.geolocation, html: document.body.innerHTML.slice(0, 300) })") }),
    );

    let nav = window
        .add_child(
            tab(
                "tab-nav",
                &format!("{base}/nav"),
                Some(WEB_STORE_ID),
                &navigations,
                &popups,
                &permissions,
            ),
            at,
            size,
        )
        .expect("tab");
    wait_done(&nav);
    std::thread::sleep(Duration::from_millis(300));
    report.insert(
        "web-navigation".into(),
        json!({ "still_at": eval(&nav, "location.href"), "handler_saw": *navigations.lock().unwrap(), "popups_denied": *popups.lock().unwrap() }),
    );

    // IPC: 웹 탭(원격 주소)에서 앱 명령이 닿는가. 대조군 = 같은 명령을 로컬 앱 주소(tauri://) webview 에서 부른다 —
    // 대조군은 닿고 웹 탭은 막혀야 "막힌 까닭이 원격 주소"다
    let probe = "window.__probe = 'pending'; window.__TAURI_INTERNALS__.invoke('spike_secret', {}).then(v => { window.__probe = 'ok:' + v }, e => { window.__probe = 'rejected:' + String(e && e.message || e) }); 'started'";
    let read_probe = |webview: &Webview<Wry>| -> Value {
        let _ = eval(webview, probe);
        let started = Instant::now();
        loop {
            let got = eval(webview, "window.__probe").unwrap_or(Value::Null);
            if got != json!("pending") || started.elapsed() > Duration::from_secs(3) {
                return got;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let ipc = window
        .add_child(
            tab(
                "tab-ipc",
                &format!("{base}/ipc"),
                Some(WEB_STORE_ID),
                &navigations,
                &popups,
                &permissions,
            ),
            at,
            size,
        )
        .expect("tab");
    wait_done(&ipc);
    step("ipc tab done");
    let control = window
        .add_child(
            WebviewBuilder::new("ipc-control", WebviewUrl::App("index.html".into())),
            at,
            size,
        )
        .expect("control");
    std::thread::sleep(Duration::from_millis(800));
    report.insert(
        "web-ipc".into(),
        json!({
            "web_tab_page_script": text_of(&ipc),
            "web_tab_app_eval": read_probe(&ipc),
            "control_local_origin": read_probe(&control),
            "control_url": eval(&control, "location.href"),
        }),
    );
    step("ipc measured");

    let html = eval(&login, "document.documentElement.outerHTML");
    let tamper = window
        .add_child(
            tab(
                "tab-tamper",
                &format!("{base}/tamper"),
                Some(WEB_STORE_ID),
                &navigations,
                &popups,
                &permissions,
            ),
            at,
            size,
        )
        .expect("tab");
    wait_done(&tamper);
    let tampered = eval(&tamper, "document.documentElement.outerHTML");
    let serializer = eval(&tamper, "new XMLSerializer().serializeToString(document)");
    report.insert(
        "web-outerhtml".into(),
        json!({
            "login_html_has_marker": html.as_ref().and_then(Value::as_str).is_some_and(|h| h.contains("login ok")),
            "login_html_len": html.as_ref().and_then(Value::as_str).map(str::len),
            "tampered_page_outerhtml": tampered,
            "tampered_page_xmlserializer_has_real_body": serializer.as_ref().and_then(Value::as_str).is_some_and(|h| h.contains("real body")),
        }),
    );

    // 캡처: 가려진 탭이 아니라 맨 위 탭(로그인 탭을 다시 앞으로)
    let _ = login.hide();
    let _ = login.show();
    let shot = png_of(&login);
    let capture = match &shot {
        Ok(png) => {
            let path = out_dir.join("tab-login.png");
            let _ = std::fs::write(&path, png);
            json!({ "ok": true, "bytes": png.len(), "file": path.display().to_string() })
        }
        Err(e) => json!({ "ok": false, "error": e }),
    };
    report.insert("web-capture".into(), capture);
    report.insert(
        "env".into(),
        json!({ "os": std::env::consts::OS, "arch": std::env::consts::ARCH, "tauri": tauri::VERSION }),
    );
    Value::Object(report.into_iter().collect())
}
