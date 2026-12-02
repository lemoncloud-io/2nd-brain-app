//! 앱 창 이동 규칙 — 앱 창은 앱 화면만 띄운다(Electron 판 will-navigate·setWindowOpenHandler 자리).
//! 링크가 앱 창을 외부 페이지로 바꾸거나 새 창을 열지 않게 한다. ui-hangul-ignore: 주석

use tauri::Url;

/// `vault://` 를 물을 수 있는 웹뷰 — 앱 창만. 웹 탭(자식 웹뷰)은 남의 페이지라 보관함을 못 본다
pub const APP_WEBVIEW: &str = "main";

/// 이 OS 에서 앱 화면의 출처 — Windows(WebView2)는 `http://tauri.localhost`, 그 밖은 `tauri://localhost`.
/// Tauri 는 이 출처에서 온 호출만 앱 화면 것으로 보고 capability 를 적용한다(시험이 앱 화면인 척 부를 때 쓴다)
pub const APP_ORIGIN: &str = if cfg!(windows) {
    "http://tauri.localhost"
} else {
    "tauri://localhost"
};

/// `vault://` 응답에 CORS 를 열어 줄 요청 출처 — 앱 화면 주소만, 그 출처를 그대로 돌려준다(`*` 를 쓰지 않는다).
/// 갇힌 iframe(`?page`)·data: 의 `null` 출처와 웹 페이지 출처는 열지 않는다
pub fn is_app_origin(origin: &str, dev_url: Option<&Url>) -> bool {
    let Ok(url) = origin.parse::<Url>() else {
        return false;
    };
    // 출처는 경로·쿼리 없는 scheme://host(:port) 뿐이다
    if !matches!(url.path(), "" | "/") || url.query().is_some() || url.fragment().is_some() {
        return false;
    }
    match url.scheme() {
        "tauri" => url.host_str() == Some("localhost") && url.port().is_none(),
        "http" | "https" => {
            (url.host_str() == Some("tauri.localhost") && url.port().is_none())
                || dev_url.is_some_and(|dev| dev.origin() == url.origin())
        }
        _ => false,
    }
}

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

    #[test]
    fn only_app_origins_get_vault_cors() {
        let dev = url("http://localhost:5174");
        for ok in [
            "tauri://localhost",
            "http://tauri.localhost",
            "https://tauri.localhost",
            "http://localhost:5174",
        ] {
            assert!(is_app_origin(ok, Some(&dev)), "{ok}");
        }
        for no in [
            "null",
            "",
            "https://example.com",
            "tauri://evil.com",
            "tauri://localhost:1",
            "http://tauri.localhost.evil.com",
            "http://vault.localhost",
            "vault://localhost",
            "http://localhost:5175",
            "tauri://localhost/page",
            "*",
        ] {
            assert!(!is_app_origin(no, Some(&dev)), "{no}");
        }
        assert!(
            !is_app_origin("http://localhost:5174", None),
            "dev origin only in dev"
        );
    }
}
