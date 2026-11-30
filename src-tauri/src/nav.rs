//! 앱 창 이동 규칙 — 앱 창은 앱 화면만 띄운다(Electron 판 will-navigate·setWindowOpenHandler 자리).
//! 링크가 앱 창을 외부 페이지로 바꾸거나 새 창을 열지 않게 한다. ui-hangul-ignore: 주석

use tauri::Url;

/// 앱 창(과 그 안의 iframe)이 갈 수 있는 주소인가.
/// WKWebView 는 iframe 이동도 같은 처리기로 묻는다 — 문서 미리보기가 쓰는 about:·blob:·data:·vault: 는 둔다
pub fn is_app_url(url: &Url, dev_url: Option<&Url>) -> bool {
    match url.scheme() {
        // mac·linux 앱 주소, 보관함 파일 프로토콜
        "tauri" | "vault" => url.host_str() == Some("localhost"),
        // 맨 위 창이 여기로 가도 불투명 origin 이라 window.api·IPC 가 없다(WKWebView 는 맨 위 data: 를 대부분 막는다)
        "about" | "blob" | "data" => true,
        "http" | "https" => {
            // Windows WebView2 는 커스텀 프로토콜을 http://<scheme>.localhost 로 서빙한다
            matches!(url.host_str(), Some("tauri.localhost" | "vault.localhost"))
                || dev_url.is_some_and(|dev| dev.origin() == url.origin())
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        s.parse().unwrap()
    }

    #[test]
    fn app_origins_pass_and_the_web_does_not() {
        let dev = url("http://localhost:5174");
        for ok in [
            "tauri://localhost/index.html",
            "http://tauri.localhost/",
            "https://tauri.localhost/x",
            "vault://localhost/a.md",
            "http://vault.localhost/a.md",
            "about:blank",
            "blob:tauri://localhost/123",
            "http://localhost:5174/src/main.tsx",
        ] {
            assert!(is_app_url(&url(ok), Some(&dev)), "{ok}");
        }
        for no in [
            "https://example.com/",
            "http://localhost:5175/",
            "http://localhost.evil.com:5174/",
            "file:///etc/passwd",
            "tauri://evil.com/",
            "vault://evil.com/",
            "doki-evil://x",
            "mailto:a@b.c",
        ] {
            assert!(!is_app_url(&url(no), Some(&dev)), "{no}");
        }
        assert!(
            !is_app_url(&url("http://localhost:5174/"), None),
            "dev origin only in dev"
        );
    }
}
