//! 미니앱 창 — 보관함 .doki/apps/<id> 의 dist 를 doki-app://<id>/ 로 띄운다(Windows WebView2 는 http://doki-app.<id>/).
//! 창마다 앱 하나: 프로토콜은 그 창의 앱 파일만 내주고, 앱 IPC 는 미니앱 창에서 온 호출을 모두 거절한다.
//! 이동은 자기 출처 안만, 새 창은 열지 않는다. ui-hangul-ignore: 개발자 주석

use std::path::Path;

use serde::Serialize;
use tauri::ipc::Invoke;
use tauri::{Runtime, Url};

/// 주소 조각에서 그대로 두는 글자 — 영숫자와 . - _ ~ (RFC 3986 unreserved)
const SEGMENT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'.')
    .remove(b'-')
    .remove(b'_')
    .remove(b'~');

/// 미니앱 창 이름 앞머리 — 이름 = miniapp-<id>
pub const WINDOW_PREFIX: &str = "miniapp-";
/// 미니앱 프로토콜
pub const SCHEME: &str = "doki-app";

/// 미니앱 창 하나를 여는 데 필요한 것 — 셸이 창을 만든다
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MiniAppWindow {
    pub id: String,
    pub title: String,
    pub url: String,
}

pub fn window_label(id: &str) -> String {
    format!("{WINDOW_PREFIX}{id}")
}

/// 창 이름이 미니앱 창이면 그 앱 id
pub fn app_of_window(label: &str) -> Option<&str> {
    label
        .strip_prefix(WINDOW_PREFIX)
        .filter(|id| doki_miniapp::is_app_id(id))
}

/// 미니앱 창의 첫 주소 — entry 는 manifest 가 확인한 dist 안 상대경로
pub fn app_url(id: &str, entry: &str) -> String {
    let encoded: Vec<String> = entry
        .split('/')
        .map(|seg| percent_encoding::utf8_percent_encode(seg, SEGMENT).to_string())
        .collect();
    format!("{SCHEME}://{id}/{}", encoded.join("/"))
}

/// 미니앱 창이 갈 수 있는 주소 — 자기 앱 출처(mac doki-app://<id>, Windows http(s)://doki-app.<id>)와 about:blank 뿐
pub fn allows_navigation(url: &Url, id: &str) -> bool {
    match url.scheme() {
        SCHEME => url.host_str() == Some(id) && url.port().is_none(),
        "http" | "https" => {
            url.host_str() == Some(format!("{SCHEME}.{id}").as_str()) && url.port().is_none()
        }
        "about" => url.as_str() == "about:blank",
        _ => false,
    }
}

/// 앱 IPC 를 거절할 웹뷰 — 미니앱 창 전부(이름 앞머리로. 이상한 id 도 거절)와 웹 탭(남의 페이지를 띄우는 자식 webview).
/// 웹 탭은 capability 가 앱 webview 에만 걸려 이미 막히지만, 같은 처리기에서 한 번 더 거절한다
pub fn refuses_invoke(label: &str) -> bool {
    label.starts_with(WINDOW_PREFIX) || doki_web::policy::is_tab_label(label)
}

/// 명령 처리기에 미니앱 창 거절을 씌운다 — 미니앱 페이지가 window.__TAURI_INTERNALS__ 로 앱 명령을 불러도 닿지 않는다
pub fn guard<R: Runtime>(
    inner: impl Fn(Invoke<R>) -> bool + Send + Sync + 'static,
) -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    move |invoke: Invoke<R>| {
        let label = invoke.message.webview_ref().label().to_string();
        if refuses_invoke(&label) {
            crate::doki_warn!(
                "refused app command {} from {label} (mini app window or web tab)",
                invoke.message.command()
            );
            invoke.resolver.reject("mini apps cannot call the app");
            return true;
        }
        inner(invoke)
    }
}

/// doki-app:// 응답 — 그 창의 앱 id 와 주소 호스트가 같을 때만 그 앱 dist 에서
pub fn miniapp_response(
    vault: Option<&Path>,
    webview: &str,
    request: &tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    let uri = request.uri();
    let refused = |status: u16, text: &str| doki_miniapp::Served {
        status,
        headers: vec![
            ("Content-Type", "text/plain; charset=utf-8".into()),
            ("X-Content-Type-Options", "nosniff".into()),
        ],
        body: text.as_bytes().to_vec(),
    };
    let served = match (app_of_window(webview), vault) {
        (Some(id), Some(vault)) if uri.host() == Some(id) => {
            doki_miniapp::serve(vault, id, uri.path())
        }
        (Some(_), None) => refused(404, "no vault"),
        _ => {
            crate::doki_warn!("refused mini app request {uri} from webview {webview}");
            refused(403, "forbidden")
        }
    };
    let mut response = tauri::http::Response::builder().status(served.status);
    for (name, value) in &served.headers {
        response = response.header(*name, value);
    }
    response.body(served.body).unwrap_or_else(|err| {
        crate::doki_warn!("mini app response for {uri}: {err}");
        tauri::http::Response::builder()
            .status(500)
            .body(Vec::new())
            .unwrap_or_default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        s.parse().unwrap()
    }

    #[test]
    fn a_mini_app_window_stays_on_its_own_origin() {
        for ok in [
            "doki-app://hello/index.html",
            "doki-app://hello/a/b?x=1#y",
            "http://doki-app.hello/index.html",
            "https://doki-app.hello/",
            "about:blank",
        ] {
            assert!(allows_navigation(&url(ok), "hello"), "{ok}");
        }
        for no in [
            "doki-app://other/index.html",
            "http://doki-app.other/",
            "http://doki-app.hello.evil.com/",
            "http://doki-app.hello:8080/",
            "https://example.com/",
            "tauri://localhost/",
            "http://tauri.localhost/",
            "vault://localhost/wiki/a.md",
            "http://vault.localhost/a.md",
            "file:///etc/passwd",
            "about:srcdoc",
            "data:text/html,hi",
            "javascript:alert(1)",
        ] {
            assert!(!allows_navigation(&url(no), "hello"), "{no}");
        }
    }

    #[test]
    fn labels_and_urls() {
        assert_eq!(window_label("hello"), "miniapp-hello");
        assert_eq!(app_of_window("miniapp-hello"), Some("hello"));
        assert_eq!(app_of_window("main"), None);
        assert_eq!(app_of_window("miniapp-../x"), None);
        assert!(refuses_invoke("miniapp-../x"));
        assert!(refuses_invoke("web-1"));
        assert!(!refuses_invoke("main"));
        assert_eq!(
            app_url("hello", "index.html"),
            "doki-app://hello/index.html"
        );
        assert_eq!(
            app_url("hello", "a b/c.html"),
            "doki-app://hello/a%20b/c.html"
        );
    }
}
