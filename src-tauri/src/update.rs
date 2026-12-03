//! 앱 업데이트 — 상태 기계(Electron 판 `update/update-state.ts`·`updater.ts`)와 tauri-plugin-updater 포트.
//! 상태 기계는 런타임 없이 도는 순수 Rust 이고, 확인·받기·설치는 `UpdaterPort` 뒤에 있다(시험은 가짜 포트).
//! 문장은 없다 — 화면이 상태 종류로 사전 문장을 만든다. ui-hangul-ignore: 주석

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Runtime};
use tauri_plugin_updater::{Update, UpdaterExt};

/// 공개 전환(lemoncloud-io 이전·이력 비밀값 스캔) 뒤에 true 로 바꾼다 — 설치본은 이 상수만 본다.
/// 레포가 private 인 동안은 꺼 둔다: 설치본은 사람이 전달하고, 주소가 private 레포면 확인마다 실패한다
pub const AUTO_UPDATE: bool = false;

/// 시작 직후는 창·받기·색인이 몰린다 — 조금 기다렸다 확인한다
pub const FIRST_CHECK: Duration = Duration::from_secs(30);
pub const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// 개발 실행에서 업데이트 주소를 바꾸는 환경 변수 — 설치본은 읽지 않는다
pub const FEED_ENV: &str = "DOKI_UPDATE_FEED";
/// Electron 판 이름 — 같이 본다
pub const FEED_ENV_LEGACY: &str = "SECOND_BRAIN_UPDATE_FEED";

/// 화면이 보는 업데이트 상태 — `kind` 값은 Electron 판 `UpdateState` 와 같다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum UpdateState {
    /// 이 빌드는 업데이트를 받지 않는다
    Off,
    /// 켜졌고 아직 확인 전
    Idle,
    Checking,
    Latest,
    Downloading {
        version: String,
        percent: u8,
    },
    /// 받아 두었다 — 다시 시작하면 설치된다
    Ready {
        version: String,
    },
    /// 확인·받기에서 났나, 받아 둔 새 버전으로 바꾸다 났나 — 할 일이 다르다
    Failed {
        during: UpdateStage,
        detail: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum UpdateStage {
    Check,
    Install,
}

/// 새 버전 정보 — 화면은 버전 이름만 쓴다
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
}

/// 상태를 바꾸는 일들
#[derive(Debug, Clone, PartialEq)]
pub enum UpdateEvent {
    Check,
    Available {
        version: String,
    },
    None,
    Progress {
        percent: f64,
    },
    Downloaded {
        version: String,
    },
    Error {
        detail: String,
    },
    /// 받아 둔 새 버전으로 다시 시작하지 못했다 — Ready 를 풀 수 있는 유일한 이벤트
    InstallFailed {
        detail: String,
    },
}

/// 상태 기계 한 걸음 — 바뀌지 않으면 같은 값을 돌려준다
pub fn reduce(state: &UpdateState, event: UpdateEvent) -> UpdateState {
    use UpdateEvent as E;
    use UpdateState as S;
    match state {
        // 꺼진 앱은 무엇을 받아도 꺼진 채다
        S::Off => return S::Off,
        // 받아 둔 새 버전은 다시 확인·실패로 잃지 않는다 — 설치 자체가 실패했을 때만 푼다
        S::Ready { .. } => {
            return match event {
                E::InstallFailed { detail } => S::Failed {
                    during: UpdateStage::Install,
                    detail,
                },
                _ => state.clone(),
            };
        }
        _ => {}
    }
    match event {
        // 받는 중에 주기 확인이 끼어도 진행률을 지우지 않는다
        E::Check => match state {
            S::Downloading { .. } | S::Checking => state.clone(),
            _ => S::Checking,
        },
        // 긴 받기 중에 같은 버전이 다시 알려져도 진행률을 0 으로 되돌리지 않는다
        E::Available { version } => match state {
            S::Downloading { version: now, .. } if *now == version => state.clone(),
            _ => S::Downloading {
                version,
                percent: 0,
            },
        },
        E::None => S::Latest,
        E::Progress { percent } => match state {
            S::Downloading { version, .. } => S::Downloading {
                version: version.clone(),
                percent: percent.round().clamp(0.0, 100.0) as u8,
            },
            _ => state.clone(),
        },
        E::Downloaded { version } => S::Ready { version },
        // 준비 전에는 설치를 부르지 않는다 — 오면 실패로 둔다
        E::InstallFailed { detail } => S::Failed {
            during: UpdateStage::Install,
            detail,
        },
        // 같은 실패는 같은 상태 — 두 번 알리지 않는다
        E::Error { detail } => match state {
            S::Failed {
                during: UpdateStage::Check,
                detail: now,
            } if *now == detail => state.clone(),
            _ => S::Failed {
                during: UpdateStage::Check,
                detail,
            },
        },
    }
}

/// 업데이트를 켤지와 어디서 받을지. 설치본은 빌드 상수만 본다 — 환경 변수로 주소를 바꿀 수 있으면 안 되므로
/// 주소 덮어쓰기는 개발 실행에서만 읽는다
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateMode {
    Off,
    On { feed: Option<String> },
}

pub fn update_mode(flag: bool, packaged: bool, feed: Option<String>) -> UpdateMode {
    if !packaged {
        return match feed {
            Some(feed) => UpdateMode::On { feed: Some(feed) },
            None => UpdateMode::Off,
        };
    }
    if flag {
        UpdateMode::On { feed: None }
    } else {
        UpdateMode::Off
    }
}

/// 환경에서 읽는 주소 — 새 이름이 먼저, 빈 값은 없는 것
pub fn feed_from_env(get: impl Fn(&str) -> Option<String>) -> Option<String> {
    [FEED_ENV, FEED_ENV_LEGACY]
        .into_iter()
        .filter_map(get)
        .find(|v| !v.is_empty())
}

/// 확인·받기·설치를 하는 쪽 — 앱은 tauri-plugin-updater, 시험은 가짜.
/// 받은 파일은 포트가 쥐고 있다(설치가 실패해도 받아 둔 그대로 다시 시도한다)
pub trait UpdaterPort: Send + Sync {
    /// 새 버전이 있으면 그 정보
    fn check(&self) -> Result<Option<UpdateInfo>, String>;
    /// 방금 찾은 새 버전을 받는다 — 진행률(0~100)을 알린다
    fn download(&self, progress: &mut dyn FnMut(f64)) -> Result<(), String>;
    /// 받아 둔 파일을 설치한다 — Windows 는 설치기를 띄우고 앱이 끝난다
    fn install(&self) -> Result<(), String>;
    /// 새 버전으로 다시 시작한다
    fn restart(&self);
}

pub type Publish = Arc<dyn Fn(&UpdateState) + Send + Sync>;
/// 설치가 앱을 끝내기 시작한다(true)·설치가 실패해 멈췄다(false)
pub type Quitting = Arc<dyn Fn(bool) + Send + Sync>;

struct Run {
    state: UpdateState,
    /// 겹친 확인(시작 확인 + 주기 확인 + 버튼)은 한 번으로 합친다
    checking: bool,
    /// 설정 칸과 사이드바가 따로 눌러도 설치는 한 번이다
    installing: bool,
}

struct Inner {
    port: Option<Arc<dyn UpdaterPort>>,
    publish: Publish,
    quitting: Quitting,
    run: Mutex<Run>,
}

/// 업데이트 상태와 그 일을 쥔 자리 — 앱 상태에 하나
#[derive(Clone)]
pub struct UpdateDesk {
    inner: Arc<Inner>,
}

impl UpdateDesk {
    /// `port` 가 None 이면 꺼진 앱이다
    pub fn new(port: Option<Arc<dyn UpdaterPort>>, publish: Publish, quitting: Quitting) -> Self {
        let state = if port.is_some() {
            UpdateState::Idle
        } else {
            UpdateState::Off
        };
        Self {
            inner: Arc::new(Inner {
                port,
                publish,
                quitting,
                run: Mutex::new(Run {
                    state,
                    checking: false,
                    installing: false,
                }),
            }),
        }
    }

    fn run(&self) -> std::sync::MutexGuard<'_, Run> {
        self.inner
            .run
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub fn state(&self) -> UpdateState {
        self.run().state.clone()
    }

    pub fn is_on(&self) -> bool {
        self.inner.port.is_some()
    }

    fn apply(&self, event: UpdateEvent) {
        let mut run = self.run();
        let next = reduce(&run.state, event);
        if next != run.state {
            run.state = next;
            // 순서가 뒤바뀌지 않게 잠금 안에서 알린다
            (self.inner.publish)(&run.state);
        }
    }

    /// 새 버전을 찾고 있으면 받아 둔다 — 끝나면(실패 포함) 돌아온다. 실패는 상태로 남고 던지지 않는다
    pub fn check(&self) {
        let Some(port) = &self.inner.port else {
            return;
        };
        {
            let mut run = self.run();
            // 받아 둔 게 있으면 다시 받지 않는다 — 다시 시작하면 설치된다
            if matches!(run.state, UpdateState::Ready { .. }) || run.checking {
                return;
            }
            run.checking = true;
        }
        // 포트가 패닉해도 다음 확인이 막히지 않게 끝에서 늘 푼다
        struct Done<'a>(&'a UpdateDesk);
        impl Drop for Done<'_> {
            fn drop(&mut self) {
                self.0.run().checking = false;
            }
        }
        let _done = Done(self);
        self.apply(UpdateEvent::Check);
        match port.check() {
            Err(detail) => self.apply(UpdateEvent::Error { detail }),
            Ok(None) => self.apply(UpdateEvent::None),
            Ok(Some(info)) => {
                self.apply(UpdateEvent::Available {
                    version: info.version.clone(),
                });
                let got =
                    port.download(&mut |percent| self.apply(UpdateEvent::Progress { percent }));
                match got {
                    Ok(()) => self.apply(UpdateEvent::Downloaded {
                        version: info.version,
                    }),
                    Err(detail) => self.apply(UpdateEvent::Error { detail }),
                }
            }
        }
    }

    /// 받아 둔 새 버전을 설치하고 다시 시작한다 — 시작했으면 true. 일은 다른 스레드에서 돈다
    pub fn install(&self) -> bool {
        let Some(port) = self.inner.port.clone() else {
            return false;
        };
        {
            let mut run = self.run();
            // 설치가 한 번 실패해도 받아 둔 파일로 다시 시도할 수 있다
            let installable = matches!(
                run.state,
                UpdateState::Ready { .. }
                    | UpdateState::Failed {
                        during: UpdateStage::Install,
                        ..
                    }
            );
            if !installable || run.installing {
                return false;
            }
            run.installing = true;
        }
        let desk = self.clone();
        std::thread::spawn(move || {
            // 창 닫기가 숨기기로 삼키지 않게 설치 전에 종료 중이라고 알린다
            (desk.inner.quitting)(true);
            match port.install() {
                Ok(()) => port.restart(),
                Err(detail) => {
                    crate::doki_warn!("update install failed: {detail}");
                    desk.run().installing = false;
                    (desk.inner.quitting)(false);
                    desk.apply(UpdateEvent::InstallFailed { detail });
                }
            }
        });
        true
    }
}

struct Pending {
    update: Update,
    bytes: Option<Vec<u8>>,
}

/// tauri-plugin-updater 로 확인·받기·설치한다. 주소·공개 키는 tauri.conf.json `plugins.updater`
pub struct TauriUpdater<R: Runtime> {
    app: AppHandle<R>,
    feed: Option<tauri::Url>,
    pending: Mutex<Option<Pending>>,
}

impl<R: Runtime> TauriUpdater<R> {
    pub fn new(app: AppHandle<R>) -> Self {
        Self {
            app,
            feed: None,
            pending: Mutex::new(None),
        }
    }

    /// 설정의 주소 대신 이 주소에서 본다 — 개발 실행·시험
    pub fn with_feed(mut self, feed: &str) -> Result<Self, String> {
        self.feed = Some(feed.parse::<tauri::Url>().map_err(|e| e.to_string())?);
        Ok(self)
    }

    fn pending(&self) -> std::sync::MutexGuard<'_, Option<Pending>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<R: Runtime> UpdaterPort for TauriUpdater<R> {
    fn check(&self) -> Result<Option<UpdateInfo>, String> {
        let mut builder = self.app.updater_builder();
        if let Some(feed) = &self.feed {
            builder = builder
                .endpoints(vec![feed.clone()])
                .map_err(|e| e.to_string())?;
        }
        let updater = builder.build().map_err(|e| e.to_string())?;
        let found = tauri::async_runtime::block_on(updater.check()).map_err(|e| e.to_string())?;
        let mut pending = self.pending();
        Ok(found.map(|update| {
            let info = UpdateInfo {
                version: update.version.clone(),
            };
            *pending = Some(Pending {
                update,
                bytes: None,
            });
            info
        }))
    }

    fn download(&self, progress: &mut dyn FnMut(f64)) -> Result<(), String> {
        let update = self
            .pending()
            .as_ref()
            .map(|p| p.update.clone())
            .ok_or("no update to download")?;
        let mut got: u64 = 0;
        let bytes = tauri::async_runtime::block_on(update.download(
            |chunk, total| {
                got += chunk as u64;
                if let Some(total) = total.filter(|t| *t > 0) {
                    progress(got as f64 * 100.0 / total as f64);
                }
            },
            || {},
        ))
        .map_err(|e| e.to_string())?;
        if let Some(p) = self.pending().as_mut() {
            p.bytes = Some(bytes);
        }
        Ok(())
    }

    fn install(&self) -> Result<(), String> {
        let pending = self.pending();
        let Some(Pending {
            update,
            bytes: Some(bytes),
        }) = pending.as_ref()
        else {
            return Err("no downloaded update".into());
        };
        update.install(bytes).map_err(|e| e.to_string())
    }

    fn restart(&self) {
        self.app.restart();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use UpdateEvent as E;
    use UpdateState as S;

    fn down(percent: u8) -> S {
        S::Downloading {
            version: "0.2.0".into(),
            percent,
        }
    }

    #[test]
    fn an_off_app_stays_off() {
        for event in [E::Check, E::None, E::Error { detail: "x".into() }] {
            assert_eq!(reduce(&S::Off, event), S::Off);
        }
    }

    #[test]
    fn check_available_progress_downloaded_walks_forward() {
        let s = reduce(&S::Idle, E::Check);
        assert_eq!(s, S::Checking);
        let s = reduce(
            &s,
            E::Available {
                version: "0.2.0".into(),
            },
        );
        assert_eq!(s, down(0));
        let s = reduce(&s, E::Progress { percent: 49.6 });
        assert_eq!(s, down(50));
        let s = reduce(
            &s,
            E::Downloaded {
                version: "0.2.0".into(),
            },
        );
        assert_eq!(
            s,
            S::Ready {
                version: "0.2.0".into()
            }
        );
        assert_eq!(reduce(&S::Checking, E::None), S::Latest);
    }

    #[test]
    fn a_periodic_check_does_not_reset_progress() {
        assert_eq!(reduce(&down(40), E::Check), down(40));
        assert_eq!(
            reduce(
                &down(40),
                E::Available {
                    version: "0.2.0".into()
                }
            ),
            down(40)
        );
        // 다른 버전이면 새로 받는다
        assert_eq!(
            reduce(
                &down(40),
                E::Available {
                    version: "0.3.0".into()
                }
            ),
            S::Downloading {
                version: "0.3.0".into(),
                percent: 0
            }
        );
    }

    #[test]
    fn progress_is_clamped_and_ignored_when_not_downloading() {
        assert_eq!(reduce(&down(1), E::Progress { percent: 250.0 }), down(100));
        assert_eq!(reduce(&down(1), E::Progress { percent: -5.0 }), down(0));
        assert_eq!(
            reduce(&S::Checking, E::Progress { percent: 5.0 }),
            S::Checking
        );
    }

    #[test]
    fn a_ready_update_survives_everything_but_an_install_failure() {
        let ready = S::Ready {
            version: "0.2.0".into(),
        };
        assert_eq!(reduce(&ready, E::Check), ready);
        assert_eq!(reduce(&ready, E::Error { detail: "x".into() }), ready);
        assert_eq!(
            reduce(
                &ready,
                E::InstallFailed {
                    detail: "no".into()
                }
            ),
            S::Failed {
                during: UpdateStage::Install,
                detail: "no".into()
            }
        );
    }

    #[test]
    fn the_same_failure_is_not_announced_twice_and_a_new_check_restarts() {
        let failed = reduce(
            &S::Checking,
            E::Error {
                detail: "off".into(),
            },
        );
        assert_eq!(
            failed,
            S::Failed {
                during: UpdateStage::Check,
                detail: "off".into()
            }
        );
        assert_eq!(
            reduce(
                &failed,
                E::Error {
                    detail: "off".into()
                }
            ),
            failed
        );
        assert_ne!(
            reduce(
                &failed,
                E::Error {
                    detail: "other".into()
                }
            ),
            failed
        );
        assert_eq!(reduce(&failed, E::Check), S::Checking);
    }

    #[test]
    fn mode_reads_only_the_constant_when_packaged() {
        let feed = Some("http://127.0.0.1:9".to_string());
        assert_eq!(update_mode(false, true, feed.clone()), UpdateMode::Off);
        assert_eq!(
            update_mode(true, true, feed.clone()),
            UpdateMode::On { feed: None }
        );
        assert_eq!(update_mode(true, false, None), UpdateMode::Off);
        assert_eq!(
            update_mode(false, false, feed.clone()),
            UpdateMode::On { feed }
        );
    }

    #[test]
    fn the_new_env_name_wins_and_the_old_one_still_works() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |key: &str| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| v.to_string())
            }
        };
        assert_eq!(
            feed_from_env(env(&[(FEED_ENV, "a"), (FEED_ENV_LEGACY, "b")])),
            Some("a".into())
        );
        assert_eq!(
            feed_from_env(env(&[(FEED_ENV_LEGACY, "b")])),
            Some("b".into())
        );
        assert_eq!(feed_from_env(env(&[(FEED_ENV, "")])), None);
    }

    /// 첫 확인은 패닉, 다음은 최신 — 패닉이 겹침 표시를 남기면 다음 확인이 돌지 않는다
    struct PanicsOnce(std::sync::atomic::AtomicBool);

    impl UpdaterPort for PanicsOnce {
        fn check(&self) -> Result<Option<UpdateInfo>, String> {
            if !self.0.swap(true, std::sync::atomic::Ordering::SeqCst) {
                panic!("port blew up");
            }
            Ok(None)
        }
        fn download(&self, _: &mut dyn FnMut(f64)) -> Result<(), String> {
            Ok(())
        }
        fn install(&self) -> Result<(), String> {
            Ok(())
        }
        fn restart(&self) {}
    }

    #[test]
    fn a_panicking_check_does_not_block_the_next_one() {
        let desk = UpdateDesk::new(
            Some(Arc::new(PanicsOnce(Default::default()))),
            Arc::new(|_| {}),
            Arc::new(|_| {}),
        );
        let first = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| desk.check()));
        assert!(first.is_err());
        desk.check();
        assert_eq!(desk.state(), UpdateState::Latest);
    }
}
