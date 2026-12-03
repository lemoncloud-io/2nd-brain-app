//! 웹 탭 — 문서 자리 위에 겹쳐 띄우는 Tauri 자식 webview 의 정책과 캡처(스파이크 D, s29 에서 명령으로 묶는다).
//! Electron 판 `src/main/web/web-views.ts` 와 같은 규칙: http(s) 밖으로 가지 않고, 권한은 전부 거절하고,
//! 웹 탭끼리는 저장 구역(로그인)을 공유하되 앱 화면과는 나눈다.
//! ui-hangul-ignore: 개발자 주석

use std::sync::mpsc;
use std::time::Duration;

use tauri::webview::{PermissionKind, PermissionResponse};
use tauri::{Runtime, Url, Webview};

pub mod policy;
pub mod tabs;

#[cfg(target_os = "macos")]
mod mac;
#[cfg(windows)]
mod win;

/// 웹 탭 저장 구역 — 모든 웹 탭이 이 하나를 같이 쓴다(로그인 유지). 앱 화면 webview 는 기본 구역이라 섞이지 않는다.
/// `WebviewBuilder::profile_identifier`(tauri 2.13) 로 준다: mac 은 WKWebsiteDataStore(macOS 14+),
/// Windows 는 같은 data directory 안의 WebView2 profile(런타임 101+) — 브라우저 프로세스는 앱 화면과 같이 쓴다
pub const WEB_STORE_ID: [u8; 16] = *b"doki-web-tabs-v1";

const CAPTURE_WAIT: Duration = Duration::from_secs(15);
const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

/// 웹 탭이 갈 수 있는 주소 — http·https 만. file:·앱 스킴으로 가면 보관함·앱에 닿는다
pub fn is_web_url(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
}

/// 웹 탭의 권한 요청 — 카메라·마이크·위치·알림 모두 거절한다(Electron 판 `setPermissionRequestHandler → false`)
pub fn deny_permission(_kind: PermissionKind) -> PermissionResponse {
    PermissionResponse::Deny
}

pub fn is_png(bytes: &[u8]) -> bool {
    bytes.starts_with(&PNG_MAGIC)
}

/// 웹 탭에 지금 그려진 화면의 PNG — 덮개(메뉴·대화상자)를 띄우는 동안 탭 자리에 대신 그린다.
/// webview 가 스스로 찍으므로 화면 기록 권한이 필요 없다. 메인 스레드가 아닌 곳에서 부른다(답을 기다린다)
pub fn png_of<R: Runtime>(webview: &Webview<R>) -> Result<Vec<u8>, String> {
    let (tx, rx) = mpsc::channel::<Result<Vec<u8>, String>>();
    webview
        .with_webview(move |platform| {
            #[cfg(target_os = "macos")]
            mac::snapshot(&platform, tx);
            #[cfg(windows)]
            win::snapshot(&platform, tx);
            #[cfg(not(any(target_os = "macos", windows)))]
            {
                let _ = (
                    &platform,
                    tx.send(Err("capture is not supported here".into())),
                );
            }
        })
        .map_err(|e| e.to_string())?;
    let png = rx
        .recv_timeout(CAPTURE_WAIT)
        .map_err(|_| "the web view did not answer the capture in time".to_string())??;
    if is_png(&png) {
        Ok(png)
    } else {
        Err("the web view returned something that is not a PNG".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_http_and_https_are_web_urls() {
        for ok in ["http://example.com/", "https://example.com/a?b#c"] {
            assert!(is_web_url(&Url::parse(ok).unwrap()), "{ok}");
        }
        for blocked in [
            "file:///etc/hosts",
            "vault://local/notes/a.md",
            "javascript:alert(1)",
            "data:text/html,hi",
            "ipc://localhost/x",
            "tauri://localhost/",
            "doki-evil://steal",
        ] {
            assert!(!is_web_url(&Url::parse(blocked).unwrap()), "{blocked}");
        }
    }

    #[test]
    fn only_png_bytes_pass_the_magic_check() {
        assert!(is_png(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0]));
        assert!(!is_png(b"GIF89a"));
        assert!(!is_png(&[]));
    }
}
