//! 웹 탭 관리 — 탭 id 별 view 의 상태와 규칙(첫 자리 보관·보이는 view 하나·넘김 간격·담기 한 번에 하나).
//! 실제 webview 를 만들고 움직이는 일은 `WebPort` 뒤에 둔다 — 앱은 Tauri 자식 webview(src-tauri `web.rs`), 시험은 가짜.
//! 잠금은 상태를 바꾸는 동안만 쥐고 port 를 부를 때는 놓는다(port 는 main 스레드를 기다릴 수 있고,
//! main 스레드의 페이지 이벤트는 이 잠금을 쥐려 한다). ui-hangul-ignore: 개발자 주석

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use serde::Serialize;
use tauri::Url;

use crate::is_web_url;
use crate::policy::{HandOff, Rect, is_tab_id};

/// 페이지를 열지 못한 까닭 — 화면 문구는 렌더러가 고른다(`src/shared/ipc/web.ts` `WebError` 와 같은 모양)
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum WebError {
    Load { code: i32, description: String },
    Crashed,
}

/// 웹 탭 하나의 지금 상태 — `web:state` 로 알린다(`src/shared/ipc/web.ts` `WebState` 와 같은 모양)
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebState {
    pub tab_id: String,
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub error: Option<WebError>,
}

/// 페이지가 다 뜬 뒤 페이지에서 읽은 것 — 주소(페이지 안 이동 포함)·제목·기록 앞뒤
#[derive(Debug, Clone, PartialEq)]
pub struct PageProbe {
    pub url: String,
    pub title: String,
    pub can_go_back: bool,
    pub can_go_forward: bool,
}

/// 담기가 읽은 페이지
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageRead {
    /// 지금 그려진 페이지의 주소와 html
    Html { url: String, html: String },
    /// 글자 수가 상한을 넘어 넘겨받지 않았다
    TooBig,
    /// 읽지 못했다(멈춤·시간 초과·페이지가 답하지 않음)
    Unreadable,
    /// 그 탭의 view 가 없다
    Gone,
}

/// 웹 view 실물 — 앱은 Tauri 자식 webview, 시험은 기록하는 가짜
pub trait WebPort: Send + Sync {
    /// 숨긴 채로 만들어 그 주소를 연다. 만들 창이 없으면 Err
    fn create(&self, tab: &str, url: &Url) -> Result<(), String>;
    /// 이미 있는 view 를 그 주소로 옮긴다
    fn load(&self, tab: &str, url: &Url) -> Result<(), String>;
    /// Some 이면 그 자리(창 좌표)에 보이고, None 이면 숨긴다
    fn place(&self, tab: &str, rect: Option<Rect>);
    fn destroy(&self, tab: &str);
    fn go_back(&self, tab: &str);
    fn go_forward(&self, tab: &str);
    fn reload(&self, tab: &str);
    fn stop(&self, tab: &str);
    /// 지금 그려진 페이지의 html — 답을 기다리므로 main 스레드가 아닌 곳에서 부른다.
    /// 글자 수가 `max_chars` 를 넘으면 html 을 넘기지 않고 `TooBig`
    fn read_html(&self, tab: &str, max_chars: u64) -> PageRead;
    /// 지금 보이는 모습의 PNG — 못 찍거나 시간이 넘으면 None
    fn capture(&self, tab: &str) -> Option<Vec<u8>>;
}

/// 웹 view 를 만들 수 없는 앱(창이 아직 없거나 시험) — 아무것도 만들지 않는다
pub struct NoPort;

impl WebPort for NoPort {
    fn create(&self, _tab: &str, _url: &Url) -> Result<(), String> {
        Err("web tabs are not available".into())
    }
    fn load(&self, _tab: &str, _url: &Url) -> Result<(), String> {
        Err("web tabs are not available".into())
    }
    fn place(&self, _tab: &str, _rect: Option<Rect>) {}
    fn destroy(&self, _tab: &str) {}
    fn go_back(&self, _tab: &str) {}
    fn go_forward(&self, _tab: &str) {}
    fn reload(&self, _tab: &str) {}
    fn stop(&self, _tab: &str) {}
    fn read_html(&self, _tab: &str, _max_chars: u64) -> PageRead {
        PageRead::Gone
    }
    fn capture(&self, _tab: &str) -> Option<Vec<u8>> {
        None
    }
}

pub type Clock = Arc<dyn Fn() -> Instant + Send + Sync>;
pub type EmitState = Arc<dyn Fn(&WebState) + Send + Sync>;

struct View {
    /// port 가 view 를 다 만들었다 — 그 전의 자리 요청은 `early` 로 둔다
    ready: bool,
    visible: bool,
    hand_off: HandOff,
    state: WebState,
}

#[derive(Default)]
struct Inner {
    views: HashMap<String, View>,
    /// view 가 생기기 전에 온 자리(창 좌표로 옮긴 것) — 한 창에 보이는 view 는 하나라 하나만 둔다. 렌더러는 자리를 레이아웃 단계에서,
    /// 만들기(`ensure`)는 그 뒤에 보내므로 첫 사각형이 먼저 온다. 버리면 다음 크기 변화까지 페이지가 안 보인다
    early: Option<(String, Rect)>,
    clipping: HashSet<String>,
}

pub struct Tabs {
    port: Arc<dyn WebPort>,
    emit: EmitState,
    now: Clock,
    inner: Arc<Mutex<Inner>>,
    /// 만들기·옮기기를 한 줄로 — 같은 탭의 view 를 둘 만들지 않는다
    making: Mutex<()>,
    /// 자리 계산부터 `place` 까지를 한 줄로 — 연달아 온 set_bounds 가 풀 스레드에서 뒤바뀌지 않게.
    /// 잠금 순서는 making → placing, inner 는 항상 마지막이며 port 를 부를 때 inner 를 쥐지 않는다
    placing: Turns,
}

/// 들어온 순서대로 차례를 주는 잠금 — `Mutex` 는 기다린 순서를 지키지 않아, 앞 호출이 `place` 하는 동안
/// 줄 선 자리들이 아무 순서로나 풀려 view 가 마지막이 아닌 자리에 남는다
#[derive(Default)]
struct Turns {
    /// (다음 번호표, 지금 차례)
    numbers: Mutex<(u64, u64)>,
    next: Condvar,
}

/// 쥐고 있는 차례 — 놓으면(패닉으로 풀려도) 다음 번호로 넘긴다
struct Turn<'a>(&'a Turns);

impl Turns {
    fn take(&self) -> Turn<'_> {
        let mut numbers = locked(&self.numbers);
        let ticket = numbers.0;
        numbers.0 += 1;
        while numbers.1 != ticket {
            numbers = self
                .next
                .wait(numbers)
                .unwrap_or_else(PoisonError::into_inner);
        }
        Turn(self)
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        locked(&self.0.numbers).1 += 1;
        self.0.next.notify_all();
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 담는 중이라고 적어 둔 탭 — 놓으면(성공이든 실패든) 풀린다
pub struct ClipTicket {
    inner: Arc<Mutex<Inner>>,
    tab: String,
}

impl Drop for ClipTicket {
    fn drop(&mut self) {
        locked(&self.inner).clipping.remove(&self.tab);
    }
}

fn web_url(raw: &str) -> Option<Url> {
    Url::parse(raw).ok().filter(is_web_url)
}

impl Tabs {
    pub fn new(port: Arc<dyn WebPort>, emit: EmitState) -> Self {
        Self {
            port,
            emit,
            now: Arc::new(Instant::now),
            inner: Arc::default(),
            making: Mutex::new(()),
            placing: Turns::default(),
        }
    }

    /// 시간을 갈아 끼운다 — 넘김 간격 시험용
    pub fn with_clock(mut self, now: Clock) -> Self {
        self.now = now;
        self
    }

    fn is_ready(&self, tab: &str) -> bool {
        locked(&self.inner)
            .views
            .get(tab)
            .is_some_and(|view| view.ready)
    }

    /// view 를 만든다 — 만들어진 뒤 기다리던 첫 자리가 이 탭 것이면 그 자리에 붙인다
    fn make(&self, tab: &str, url: &Url) -> bool {
        {
            let mut inner = locked(&self.inner);
            inner.views.insert(
                tab.to_string(),
                View {
                    ready: false,
                    visible: false,
                    hand_off: HandOff::default(),
                    state: WebState {
                        tab_id: tab.to_string(),
                        url: url.to_string(),
                        title: String::new(),
                        loading: true,
                        can_go_back: false,
                        can_go_forward: false,
                        error: None,
                    },
                },
            );
        }
        if let Err(err) = self.port.create(tab, url) {
            eprintln!("[doki-web] could not make the web view for {tab}: {err}");
            locked(&self.inner).views.remove(tab);
            return false;
        }
        let _placing = self.placing.take();
        let waiting = {
            let mut inner = locked(&self.inner);
            let Some(view) = inner.views.get_mut(tab) else {
                // 만드는 동안 닫혔다
                drop(inner);
                self.port.destroy(tab);
                return false;
            };
            view.ready = true;
            match inner.early.take() {
                Some((id, rect)) if id == tab => {
                    if let Some(view) = inner.views.get_mut(tab) {
                        view.visible = true;
                    }
                    Some(rect)
                }
                other => {
                    inner.early = other;
                    None
                }
            }
        };
        if let Some(rect) = waiting {
            self.port.place(tab, Some(rect));
        }
        true
    }

    /// 그 탭의 view 가 없으면 만들어 주소를 연다 — 이미 있으면 그대로 둔다. http(s) 가 아니면 아무 일도 없다
    pub fn ensure(&self, tab: &str, url: &str) {
        let Some(url) = web_url(url).filter(|_| is_tab_id(tab)) else {
            return;
        };
        let _making = locked(&self.making);
        if locked(&self.inner).views.contains_key(tab) {
            return;
        }
        self.make(tab, &url);
    }

    /// 그 탭의 view 를 그 주소로 옮긴다(없으면 만든다). http(s) 가 아니면 거절해 false
    pub fn navigate(&self, tab: &str, url: &str) -> bool {
        let Some(url) = web_url(url).filter(|_| is_tab_id(tab)) else {
            return false;
        };
        let _making = locked(&self.making);
        if self.is_ready(tab) {
            if let Err(err) = self.port.load(tab, &url) {
                eprintln!("[doki-web] could not load {url} in {tab}: {err}");
                return false;
            }
            return true;
        }
        self.make(tab, &url)
    }

    /// 그 탭의 view 를 사각형에 띄운다(같은 창의 다른 웹 view 는 숨는다). None 이면 숨긴다.
    /// 값이 이상하면 무시한다. `zoom` 은 앱 화면 확대 배율(없으면 1)
    pub fn set_bounds(&self, tab: &str, rect: Option<Rect>, zoom: f64) {
        if !is_tab_id(tab) || rect.is_some_and(|r| !r.is_valid()) {
            return;
        }
        let _placing = self.placing.take();
        let mut hide = Vec::new();
        let mut show = None;
        {
            let mut inner = locked(&self.inner);
            let ready = inner.views.get(tab).is_some_and(|view| view.ready);
            match rect {
                Some(rect) if !ready => inner.early = Some((tab.to_string(), rect.scaled(zoom))),
                Some(_) => inner.early = None,
                None if inner.early.as_ref().is_some_and(|(id, _)| id == tab) => inner.early = None,
                None => {}
            }
            for (id, view) in inner.views.iter_mut().filter(|(_, view)| view.ready) {
                if id == tab
                    && let Some(rect) = rect
                {
                    view.visible = true;
                    show = Some((id.clone(), rect.scaled(zoom)));
                } else if (id == tab || rect.is_some()) && view.visible {
                    // 한 창에 보이는 웹 view 는 하나다 — 다른 탭의 것은 숨긴다
                    view.visible = false;
                    hide.push(id.clone());
                }
            }
        }
        for id in hide {
            self.port.place(&id, None);
        }
        if let Some((id, rect)) = show {
            self.port.place(&id, Some(rect));
        }
    }

    /// 탭을 닫았다 — view 를 파기한다. 없는 탭이면 아무 일도 없다
    pub fn close(&self, tab: &str) {
        if !is_tab_id(tab) {
            return;
        }
        let _making = locked(&self.making);
        let existed = {
            let mut inner = locked(&self.inner);
            if inner.early.as_ref().is_some_and(|(id, _)| id == tab) {
                inner.early = None;
            }
            inner.views.remove(tab).is_some()
        };
        if existed {
            self.port.destroy(tab);
        }
    }

    /// 앱 화면이 다시 불러와 탭 상태가 사라졌다 — 남은 view 는 고아라 모두 치운다
    pub fn close_all(&self) {
        let _making = locked(&self.making);
        let gone: Vec<String> = {
            let mut inner = locked(&self.inner);
            inner.early = None;
            inner.views.drain().map(|(tab, _)| tab).collect()
        };
        for tab in gone {
            self.port.destroy(&tab);
        }
    }

    pub fn back(&self, tab: &str) {
        if is_tab_id(tab) && self.is_ready(tab) {
            self.port.go_back(tab);
        }
    }

    pub fn forward(&self, tab: &str) {
        if is_tab_id(tab) && self.is_ready(tab) {
            self.port.go_forward(tab);
        }
    }

    pub fn reload(&self, tab: &str) {
        if is_tab_id(tab) && self.is_ready(tab) {
            self.port.reload(tab);
        }
    }

    pub fn stop(&self, tab: &str) {
        if !is_tab_id(tab) || !self.is_ready(tab) {
            return;
        }
        self.port.stop(tab);
        // 멈춤은 끝 알림이 안 오는 플랫폼이 있다 — 멈춘 줄 알린다
        self.update(tab, |state| state.loading = false);
    }

    /// 담기를 시작한다고 적는다 — 그 탭을 이미 담는 중이면 None
    pub fn begin_clip(&self, tab: &str) -> Option<ClipTicket> {
        if !locked(&self.inner).clipping.insert(tab.to_string()) {
            return None;
        }
        Some(ClipTicket {
            inner: Arc::clone(&self.inner),
            tab: tab.to_string(),
        })
    }

    /// 담기용으로 그 탭의 그려진 페이지를 읽는다 — 답을 기다리므로 main 스레드가 아닌 곳에서 부른다
    pub fn read_page(&self, tab: &str, max_chars: u64) -> PageRead {
        if !is_tab_id(tab) || !self.is_ready(tab) {
            return PageRead::Gone;
        }
        self.port.read_html(tab, max_chars)
    }

    /// 덮개용 모습(PNG) — 없는 탭이면 None
    pub fn capture(&self, tab: &str) -> Option<Vec<u8>> {
        if !is_tab_id(tab) || !self.is_ready(tab) {
            return None;
        }
        self.port.capture(tab)
    }

    /// 새 탭·기본 브라우저로 넘겨도 되나 — 보이는 탭이고 직전 넘김에서 1초가 지났을 때만
    pub fn hand_off(&self, tab: &str) -> bool {
        let now = (self.now)();
        let mut inner = locked(&self.inner);
        let Some(view) = inner.views.get_mut(tab).filter(|view| view.ready) else {
            return false;
        };
        let visible = view.visible;
        view.hand_off.pass(visible, now)
    }

    /// 이 탭의 view 가 보이는가
    pub fn is_visible(&self, tab: &str) -> bool {
        locked(&self.inner)
            .views
            .get(tab)
            .is_some_and(|view| view.ready && view.visible)
    }

    fn update(&self, tab: &str, change: impl FnOnce(&mut WebState)) {
        let state = {
            let mut inner = locked(&self.inner);
            let Some(view) = inner.views.get_mut(tab) else {
                return;
            };
            change(&mut view.state);
            view.state.clone()
        };
        (self.emit)(&state);
    }

    /// 페이지 불러오기가 시작됐다
    pub fn page_started(&self, tab: &str, url: &str) {
        self.update(tab, |state| {
            state.url = url.to_string();
            state.loading = true;
            state.error = None;
        });
    }

    /// 페이지 불러오기가 끝났다
    pub fn page_finished(&self, tab: &str, url: &str) {
        self.update(tab, |state| {
            state.url = url.to_string();
            state.loading = false;
        });
    }

    pub fn title_changed(&self, tab: &str, title: &str) {
        self.update(tab, |state| state.title = title.to_string());
    }

    /// 다 뜬 페이지에서 읽은 값 — 페이지 안 이동의 주소·기록 앞뒤를 맞춘다
    pub fn probed(&self, tab: &str, probe: PageProbe) {
        self.update(tab, |state| {
            if !probe.url.is_empty() {
                state.url = probe.url;
            }
            state.title = probe.title;
            state.can_go_back = probe.can_go_back;
            state.can_go_forward = probe.can_go_forward;
        });
    }

    /// 페이지 프로세스가 죽었다
    pub fn crashed(&self, tab: &str) {
        self.update(tab, |state| {
            state.loading = false;
            state.error = Some(WebError::Crashed);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[derive(Default)]
    struct Log(Mutex<Vec<String>>);

    impl WebPort for Log {
        fn create(&self, tab: &str, url: &Url) -> Result<(), String> {
            locked(&self.0).push(format!("create {tab} {url}"));
            Ok(())
        }
        fn load(&self, tab: &str, url: &Url) -> Result<(), String> {
            locked(&self.0).push(format!("load {tab} {url}"));
            Ok(())
        }
        fn place(&self, tab: &str, rect: Option<Rect>) {
            let at = rect.map_or("hide".to_string(), |r| {
                format!("{},{},{},{}", r.x, r.y, r.width, r.height)
            });
            locked(&self.0).push(format!("place {tab} {at}"));
        }
        fn destroy(&self, tab: &str) {
            locked(&self.0).push(format!("destroy {tab}"));
        }
        fn go_back(&self, tab: &str) {
            locked(&self.0).push(format!("back {tab}"));
        }
        fn go_forward(&self, _: &str) {}
        fn reload(&self, _: &str) {}
        fn stop(&self, tab: &str) {
            locked(&self.0).push(format!("stop {tab}"));
        }
        fn read_html(&self, _: &str, _: u64) -> PageRead {
            PageRead::Unreadable
        }
        fn capture(&self, _: &str) -> Option<Vec<u8>> {
            None
        }
    }

    fn rect(x: f64) -> Rect {
        Rect {
            x,
            y: 2.0,
            width: 300.0,
            height: 200.0,
        }
    }

    fn tabs() -> (Tabs, Arc<Log>, Arc<Mutex<Vec<WebState>>>) {
        let log = Arc::new(Log::default());
        let states: Arc<Mutex<Vec<WebState>>> = Arc::default();
        let sink = Arc::clone(&states);
        let tabs = Tabs::new(
            log.clone(),
            Arc::new(move |state| locked(&sink).push(state.clone())),
        );
        (tabs, log, states)
    }

    fn taken(log: &Log) -> Vec<String> {
        std::mem::take(&mut *locked(&log.0))
    }

    #[test]
    fn only_web_addresses_make_a_view() {
        let (tabs, log, _) = tabs();
        for bad in [
            "file:///etc/hosts",
            "javascript:1",
            "vault://localhost/a",
            "tauri://localhost/",
            "data:text/html,x",
            "nope",
            "",
        ] {
            tabs.ensure("1", bad);
            assert!(!tabs.navigate("1", bad), "{bad}");
        }
        assert!(taken(&log).is_empty());
        tabs.ensure("1", "https://example.com/");
        tabs.ensure("1", "https://other.example/");
        assert_eq!(taken(&log), ["create 1 https://example.com/"]);
        assert!(tabs.navigate("1", "http://other.example/x"));
        assert_eq!(taken(&log), ["load 1 http://other.example/x"]);
    }

    #[test]
    fn the_first_rect_that_comes_before_the_view_is_kept() {
        let (tabs, log, _) = tabs();
        tabs.set_bounds("1", Some(rect(5.0)), 1.0);
        assert!(taken(&log).is_empty());
        tabs.ensure("2", "https://example.com/");
        // 다른 탭의 view 가 먼저 생겨도 기다리는 자리는 그 탭 것이다
        assert_eq!(taken(&log), ["create 2 https://example.com/"]);
        tabs.ensure("1", "https://example.com/");
        assert_eq!(
            taken(&log),
            ["create 1 https://example.com/", "place 1 5,2,300,200"]
        );
        assert!(tabs.is_visible("1"));
    }

    #[test]
    fn hiding_the_waiting_tab_forgets_its_early_rect() {
        let (tabs, log, _) = tabs();
        tabs.set_bounds("1", Some(rect(5.0)), 1.0);
        tabs.set_bounds("1", None, 1.0);
        tabs.ensure("1", "https://example.com/");
        assert_eq!(taken(&log), ["create 1 https://example.com/"]);
        assert!(!tabs.is_visible("1"));
    }

    #[test]
    fn one_visible_view_per_window() {
        let (tabs, log, _) = tabs();
        tabs.ensure("1", "https://a.example/");
        tabs.ensure("2", "https://b.example/");
        taken(&log);
        tabs.set_bounds("1", Some(rect(1.0)), 1.0);
        tabs.set_bounds("2", Some(rect(2.0)), 2.0);
        assert_eq!(
            taken(&log),
            ["place 1 1,2,300,200", "place 1 hide", "place 2 4,4,600,400"]
        );
        tabs.set_bounds("2", None, 1.0);
        assert_eq!(taken(&log), ["place 2 hide"]);
        assert!(!tabs.is_visible("1") && !tabs.is_visible("2"));
    }

    #[test]
    fn bad_ids_and_rects_do_nothing() {
        let (tabs, log, _) = tabs();
        tabs.ensure("", "https://example.com/");
        tabs.ensure(&"x".repeat(65), "https://example.com/");
        assert!(taken(&log).is_empty());
        tabs.ensure("1", "https://example.com/");
        taken(&log);
        tabs.set_bounds(
            "1",
            Some(Rect {
                x: 0.0,
                y: 0.0,
                width: -1.0,
                height: 5.0,
            }),
            1.0,
        );
        tabs.set_bounds(
            "1",
            Some(Rect {
                x: f64::NAN,
                y: 0.0,
                width: 1.0,
                height: 5.0,
            }),
            1.0,
        );
        tabs.close("missing");
        tabs.back("missing");
        assert!(taken(&log).is_empty());
        assert!(!tabs.is_visible("1"));
    }

    #[test]
    fn closing_destroys_once_and_close_all_clears_everything() {
        let (tabs, log, _) = tabs();
        tabs.ensure("1", "https://a.example/");
        tabs.ensure("2", "https://b.example/");
        taken(&log);
        tabs.close("1");
        tabs.close("1");
        assert_eq!(taken(&log), ["destroy 1"]);
        tabs.set_bounds("3", Some(rect(1.0)), 1.0);
        tabs.close_all();
        assert_eq!(taken(&log), ["destroy 2"]);
        // 기다리던 자리도 지워진다
        tabs.ensure("3", "https://c.example/");
        assert_eq!(taken(&log), ["create 3 https://c.example/"]);
    }

    #[test]
    fn page_events_build_the_state_the_screen_reads() {
        let (tabs, _, states) = tabs();
        tabs.ensure("1", "https://a.example/");
        tabs.page_started("1", "https://a.example/");
        tabs.title_changed("1", "A");
        tabs.page_finished("1", "https://a.example/");
        tabs.probed(
            "1",
            PageProbe {
                url: "https://a.example/#x".into(),
                title: "A!".into(),
                can_go_back: true,
                can_go_forward: false,
            },
        );
        tabs.page_started("nope", "https://z.example/");
        let seen = locked(&states);
        assert_eq!(seen.len(), 4);
        assert!(seen[0].loading && seen[0].error.is_none());
        assert_eq!(seen[1].title, "A");
        assert!(!seen[2].loading);
        let last = &seen[3];
        assert_eq!(
            (last.url.as_str(), last.title.as_str(), last.can_go_back),
            ("https://a.example/#x", "A!", true)
        );
        let json = serde_json::to_value(last).unwrap();
        assert_eq!(json["tabId"], "1");
        assert_eq!(json["canGoBack"], true);
        assert_eq!(json["error"], serde_json::Value::Null);
    }

    #[test]
    fn crash_and_load_errors_serialize_like_the_old_contract() {
        assert_eq!(
            serde_json::to_value(WebError::Crashed).unwrap(),
            serde_json::json!({ "kind": "crashed" })
        );
        assert_eq!(
            serde_json::to_value(WebError::Load {
                code: -105,
                description: "dns".into()
            })
            .unwrap(),
            serde_json::json!({ "kind": "load", "code": -105, "description": "dns" })
        );
    }

    #[test]
    fn stopping_marks_the_page_as_no_longer_loading() {
        let (tabs, log, states) = tabs();
        tabs.ensure("1", "https://a.example/");
        tabs.page_started("1", "https://a.example/");
        taken(&log);
        tabs.stop("1");
        assert_eq!(taken(&log), ["stop 1"]);
        assert!(!locked(&states).last().unwrap().loading);
    }

    #[test]
    fn one_clip_per_tab_at_a_time() {
        let (tabs, _, _) = tabs();
        let first = tabs.begin_clip("1").expect("first");
        assert!(tabs.begin_clip("1").is_none());
        assert!(tabs.begin_clip("2").is_some());
        drop(first);
        assert!(tabs.begin_clip("1").is_some());
    }

    #[test]
    fn hand_off_follows_visibility_and_the_clock() {
        let log = Arc::new(Log::default());
        let start = Instant::now();
        let offset = Arc::new(Mutex::new(Duration::ZERO));
        let clock = Arc::clone(&offset);
        let tabs =
            Tabs::new(log, Arc::new(|_| {})).with_clock(Arc::new(move || start + *locked(&clock)));
        tabs.ensure("1", "https://a.example/");
        assert!(!tabs.hand_off("1"), "hidden");
        tabs.set_bounds("1", Some(rect(1.0)), 1.0);
        assert!(tabs.hand_off("1"));
        *locked(&offset) = Duration::from_millis(900);
        assert!(!tabs.hand_off("1"));
        *locked(&offset) = Duration::from_millis(1000);
        assert!(tabs.hand_off("1"));
        assert!(!tabs.hand_off("missing"));
    }
}
