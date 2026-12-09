//! 보관함 도구 창 — Doki 가 켠(또는 이미 떠 있던) 로컬 도구를 도구마다 따로 창으로 연다.
//! 창 이름은 `tool-<포트>` 라 같은 도구(같은 출처)는 창 하나다. 창 안 이동은 그 출처와 about:blank 만,
//! 다른 http(s) 주소는 기본 브라우저로 넘긴다. 앱 명령(IPC)은 도구 창·웹 탭에서 닿지 않는다(`guard`).
//! ui-hangul-ignore: 개발자 주석

use tauri::Runtime;
use tauri::Url;
use tauri::ipc::Invoke;

/// 도구 창 이름 앞머리
pub const WINDOW_PREFIX: &str = "tool-";

/// 도구 창 이름 — 루프백 http 주소만, 포트로 가른다(같은 도구는 창 하나)
pub fn window_label(url: &Url) -> Option<String> {
    if url.scheme() != "http" || !doki_launch::is_local_url(url.as_str()) {
        return None;
    }
    url.port_or_known_default()
        .map(|port| format!("{WINDOW_PREFIX}{port}"))
}

/// 도구 창 안에서 그대로 갈 수 있는 주소 — 처음 연 출처와 about:blank
pub fn stays_inside(to: &Url, home: &Url) -> bool {
    to.as_str() == "about:blank" || to.origin() == home.origin()
}

/// 앱 IPC 를 거절할 웹뷰 — 도구 창 전부와 웹 탭(남의 페이지를 띄우는 자식 webview).
/// 둘 다 capability 가 앱 webview 에만 걸려 이미 막히지만, 같은 처리기에서 한 번 더 거절한다
pub fn refuses_invoke(label: &str) -> bool {
    label.starts_with(WINDOW_PREFIX) || doki_web::policy::is_tab_label(label)
}

/// 명령 처리기에 거절을 씌운다 — 도구 페이지가 window.__TAURI_INTERNALS__ 로 앱 명령을 불러도 닿지 않는다
pub fn guard<R: Runtime>(
    inner: impl Fn(Invoke<R>) -> bool + Send + Sync + 'static,
) -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    move |invoke: Invoke<R>| {
        let label = invoke.message.webview_ref().label().to_string();
        if refuses_invoke(&label) {
            crate::doki_warn!(
                "refused app command {} from {label} (tool window or web tab)",
                invoke.message.command()
            );
            invoke.resolver.reject("this page cannot call the app");
            return true;
        }
        inner(invoke)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        s.parse().unwrap()
    }

    #[test]
    fn one_window_per_loopback_port() {
        assert_eq!(
            window_label(&url("http://127.0.0.1:8778/apps/workbench")).as_deref(),
            Some("tool-8778")
        );
        assert_eq!(
            window_label(&url("http://localhost:8778/")).as_deref(),
            Some("tool-8778")
        );
        assert_eq!(window_label(&url("https://example.com/")), None);
        assert_eq!(window_label(&url("http://10.0.0.1:8778/")), None);
    }

    #[test]
    fn navigation_stays_on_the_tool_origin() {
        let home = url("http://127.0.0.1:8778/");
        assert!(stays_inside(
            &url("http://127.0.0.1:8778/apps/x?y=1"),
            &home
        ));
        assert!(stays_inside(&url("about:blank"), &home));
        assert!(!stays_inside(&url("http://127.0.0.1:9000/"), &home));
        assert!(!stays_inside(&url("https://github.com/"), &home));
    }

    #[test]
    fn tool_windows_and_web_tabs_cannot_call_the_app() {
        assert!(refuses_invoke("tool-8778"));
        assert!(refuses_invoke(&doki_web::policy::label_of("x")));
        assert!(!refuses_invoke("main"));
    }
}
