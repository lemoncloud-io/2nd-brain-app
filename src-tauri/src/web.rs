//! 웹 탭 실물 — 앱 창에 자식 webview 로 붙인다(Electron 판 `main/web/web-views.ts` 의 WebContentsView 자리, 스파이크 D).
//! 규칙(어느 주소·언제 넘기나·한 창에 보이는 view 하나)은 `doki_web::tabs::Tabs` 가 정하고, 여기는 Tauri 를 부르는 일만 한다.
//! 페이지는 남의 글이다: 앱 명령·IPC 를 열지 않고(`initialization_script` 없음, capability 는 앱 webview 만) 앱이 읽을 때만
//! `eval_with_callback` 으로 값을 받는다. ui-hangul-ignore: 주석

use std::sync::mpsc::channel;
use std::time::Duration;

use doki_web::policy::{CAPTURE_WAIT, CLIP_READ_WAIT, Rect, label_of};
use doki_web::tabs::{PageProbe, PageRead, WebPort};
use doki_web::{WEB_STORE_ID, deny_permission, is_web_url, png_of};
use serde::Deserialize;
use serde_json::Value;
use tauri::webview::{DownloadEvent, NewWindowResponse, PageLoadEvent};
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, Runtime, Url, Webview, WebviewBuilder,
    WebviewUrl,
};

use crate::state::AppState;

/// 만들 때의 크기 — 만든 직후 숨기고 자리는 `place` 가 정한다
const HIDDEN_SIZE: f64 = 1.0;

/// 페이지가 다 뜬 뒤 읽는 값 — 기록 앞뒤는 Navigation API 가 있으면 그것을(WebView2·최신 WebKit), 없으면 기록 길이로 어림한다.
/// 앞으로 가기는 어림할 길이 없어 false 다
const PROBE_JS: &str = "(() => { const n = window.navigation; \
return { url: location.href, title: document.title, \
back: n ? n.canGoBack : history.length > 1, forward: n ? n.canGoForward : false } })()";

/// 제목은 남의 글이다 — 탭 이름·알림에 길게 실리지 않게 자른다
const TITLE_LIMIT: usize = 500;

#[derive(Deserialize)]
struct Probe {
    url: String,
    title: String,
    back: bool,
    forward: bool,
}

/// 앱 창에 자식 webview 를 붙이는 `WebPort`
pub struct TauriWebPort<R: Runtime> {
    app: AppHandle<R>,
}

impl<R: Runtime> TauriWebPort<R> {
    pub fn new(app: AppHandle<R>) -> Self {
        Self { app }
    }

    fn view(&self, tab: &str) -> Option<Webview<R>> {
        self.app.get_webview(&label_of(tab))
    }

    /// 페이지 쪽 값을 읽는다 — 원격 페이지에 IPC 를 열지 않고 앱이 직접 읽는 길이다
    fn read(&self, view: &Webview<R>, js: String, wait: Duration) -> Option<Value> {
        let (tx, rx) = channel();
        view.eval_with_callback(js, move |raw| {
            let _ = tx.send(raw);
        })
        .ok()?;
        serde_json::from_str(&rx.recv_timeout(wait).ok()?).ok()
    }

    fn builder(&self, tab: &str, url: &Url) -> WebviewBuilder<R> {
        let (loaded, titled, popped, downloaded) = (
            self.app.clone(),
            self.app.clone(),
            self.app.clone(),
            self.app.clone(),
        );
        let ids = [
            tab.to_string(),
            tab.to_string(),
            tab.to_string(),
            tab.to_string(),
        ];
        let [load_tab, title_tab, pop_tab, download_tab] = ids;
        WebviewBuilder::new(label_of(tab), WebviewUrl::External(url.clone()))
            // 웹 탭끼리 로그인을 나누고 앱 화면과는 섞이지 않는 저장 구역.
            // macOS 13 이하는 따로 둔 구역이 없어 wry 가 기본 구역으로 연다(wry 0.58 wkwebview — 죽지 않는다).
            // 그때도 사이트끼리는 출처로 갈리고 앱 화면(tauri://)과 저장소를 나누지 않을 뿐이다
            .profile_identifier(WEB_STORE_ID)
            // http(s) 밖으로는 가지 않는다 — file:·vault: 로 가면 보관함에 닿는다
            .on_navigation(|to| {
                let ok = is_web_url(to);
                if !ok {
                    crate::doki_warn!("blocked web tab navigation to {to}");
                }
                ok
            })
            // 새 창은 열지 않는다 — 열려던 주소는 렌더러가 같은 창의 새 웹 탭으로 연다
            .on_new_window(move |to, _features| {
                if let Some(state) = popped.try_state::<AppState>() {
                    state.web_new_window(&pop_tab, to.as_str());
                }
                NewWindowResponse::Deny
            })
            // 파일 받기는 앱 안에서 하지 않고 기본 브라우저로 넘긴다
            .on_download(move |_view, event| {
                if let DownloadEvent::Requested { url, .. } = event
                    && let Some(state) = downloaded.try_state::<AppState>()
                {
                    state.web_download(&download_tab, url.as_str());
                }
                false
            })
            // 위치·알림·카메라·클립보드 읽기 같은 권한은 전부 거절한다
            .on_permission_request(|_view, kind| deny_permission(kind))
            .on_document_title_changed(move |_view, title| {
                if let Some(state) = titled.try_state::<AppState>() {
                    let title: String = title.chars().take(TITLE_LIMIT).collect();
                    state.web().title_changed(&title_tab, &title);
                }
            })
            .on_page_load(move |view, payload| {
                let Some(state) = loaded.try_state::<AppState>() else {
                    return;
                };
                match payload.event() {
                    PageLoadEvent::Started => {
                        state.web().page_started(&load_tab, payload.url().as_str())
                    }
                    PageLoadEvent::Finished => {
                        state.web().page_finished(&load_tab, payload.url().as_str());
                        let (app, tab) = (loaded.clone(), load_tab.clone());
                        let asked = view.eval_with_callback(PROBE_JS, move |raw| {
                            let Ok(probe) = serde_json::from_str::<Probe>(&raw) else {
                                return;
                            };
                            if let Some(state) = app.try_state::<AppState>() {
                                state.web().probed(
                                    &tab,
                                    PageProbe {
                                        url: probe.url,
                                        title: probe.title.chars().take(TITLE_LIMIT).collect(),
                                        can_go_back: probe.back,
                                        can_go_forward: probe.forward,
                                    },
                                );
                            }
                        });
                        if let Err(err) = asked {
                            crate::doki_warn!("web tab probe: {err}");
                        }
                    }
                }
            })
    }
}

impl<R: Runtime> WebPort for TauriWebPort<R> {
    fn create(&self, tab: &str, url: &Url) -> Result<(), String> {
        let window = crate::window::app_window(&self.app).ok_or("the app window is gone")?;
        let view = window
            .add_child(
                self.builder(tab, url),
                LogicalPosition::new(0.0, 0.0),
                LogicalSize::new(HIDDEN_SIZE, HIDDEN_SIZE),
            )
            .map_err(|err| err.to_string())?;
        // 자리가 정해지기 전에는 보이지 않는다
        view.hide().map_err(|err| err.to_string())
    }

    fn load(&self, tab: &str, url: &Url) -> Result<(), String> {
        let view = self.view(tab).ok_or("the web view is gone")?;
        view.navigate(url.clone()).map_err(|err| err.to_string())
    }

    fn place(&self, tab: &str, rect: Option<Rect>) {
        let Some(view) = self.view(tab) else {
            return;
        };
        let moved = match rect {
            Some(rect) => view
                .set_bounds(tauri::Rect {
                    position: LogicalPosition::new(rect.x, rect.y).into(),
                    size: LogicalSize::new(rect.width, rect.height).into(),
                })
                .and_then(|()| view.show()),
            None => view.hide(),
        };
        if let Err(err) = moved {
            crate::doki_warn!("place web tab: {err}");
        }
    }

    fn destroy(&self, tab: &str) {
        if let Some(view) = self.view(tab)
            && let Err(err) = view.close()
        {
            crate::doki_warn!("close web tab: {err}");
        }
    }

    fn go_back(&self, tab: &str) {
        if let Some(view) = self.view(tab) {
            let _ = view.eval("history.back()");
        }
    }

    fn go_forward(&self, tab: &str) {
        if let Some(view) = self.view(tab) {
            let _ = view.eval("history.forward()");
        }
    }

    fn reload(&self, tab: &str) {
        if let Some(view) = self.view(tab)
            && let Err(err) = view.reload()
        {
            crate::doki_warn!("reload web tab: {err}");
        }
    }

    fn stop(&self, tab: &str) {
        if let Some(view) = self.view(tab) {
            let _ = view.eval("window.stop()");
        }
    }

    fn read_html(&self, tab: &str, max_chars: u64) -> PageRead {
        let Some(view) = self.view(tab) else {
            return PageRead::Gone;
        };
        // 글자 수가 상한을 넘으면 html 대신 false — 큰 페이지를 앱으로 넘겨받지 않는다
        let js = format!(
            "(() => {{ const h = document.documentElement.outerHTML; return h.length > {max_chars} ? false : h }})()"
        );
        match self.read(&view, js, CLIP_READ_WAIT) {
            Some(Value::Bool(false)) => PageRead::TooBig,
            Some(Value::String(html)) => PageRead::Html {
                url: view.url().map(|url| url.to_string()).unwrap_or_default(),
                html,
            },
            _ => PageRead::Unreadable,
        }
    }

    fn capture(&self, tab: &str) -> Option<Vec<u8>> {
        let view = self.view(tab)?;
        // 페이지가 멈추면 답이 안 온다 — 기다림을 끊는다(찍는 쪽은 뒤에서 끝나면 버려진다)
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(png_of(&view));
        });
        rx.recv_timeout(CAPTURE_WAIT).ok()?.ok()
    }
}
