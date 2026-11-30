//! 앱 전체가 함께 쓰는 상태 — 명령은 런타임에 묶이지 않게 `State<AppState>` 만 받는다
//! (이벤트도 여기 든 `emit` 으로 보낸다 — 테스트는 mock runtime 으로 같은 명령을 부른다). ui-hangul-ignore: 주석

use std::sync::{Mutex, MutexGuard, PoisonError};

use doki_settings::{Language, SettingsStore, Theme};
use serde::Serialize;
use specta::Type;

type Emit = Box<dyn Fn(&str, serde_json::Value) + Send + Sync>;

/// Node 의 `process.platform` 값 — 렌더러 `AppInfo.platform` 과 같은 이름
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Darwin,
    Win32,
    Linux,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Darwin
        } else if cfg!(windows) {
            Self::Win32
        } else {
            Self::Linux
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub platform: Platform,
    /// `AppApi` 모양을 Electron 을 지울 때까지 유지한다 — Tauri 판은 셸 이름과 버전을 담는다
    pub electron_version: String,
}

impl AppInfo {
    pub fn current(version: &str) -> Self {
        Self {
            version: version.to_string(),
            platform: Platform::current(),
            electron_version: format!("tauri {}", tauri::VERSION),
        }
    }
}

/// 첫 페인트 전에 렌더러가 읽는 값 — `window.__DOKI_BOOT__`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
pub struct BootState {
    pub theme: Theme,
    pub language: Language,
}

pub struct AppState {
    settings: SettingsStore,
    /// settings.json 읽고-고치고-쓰기를 한 줄로 세운다 — 두 명령이 겹쳐 한쪽 변경을 잃지 않게
    settings_lock: Mutex<()>,
    info: AppInfo,
    emit: Emit,
}

impl AppState {
    pub fn new(
        settings: SettingsStore,
        info: AppInfo,
        emit: impl Fn(&str, serde_json::Value) + Send + Sync + 'static,
    ) -> Self {
        Self {
            settings,
            settings_lock: Mutex::new(()),
            info,
            emit: Box::new(emit),
        }
    }

    pub fn settings(&self) -> &SettingsStore {
        &self.settings
    }

    pub fn settings_lock(&self) -> MutexGuard<'_, ()> {
        // 잠금은 데이터를 들지 않는다 — 다른 명령이 패닉했어도 이어서 쓴다
        self.settings_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub fn info(&self) -> &AppInfo {
        &self.info
    }

    pub fn emit(&self, event: &str, payload: impl Serialize) {
        match serde_json::to_value(payload) {
            Ok(value) => (self.emit)(event, value),
            Err(err) => eprintln!("[doki] event {event} payload: {err}"),
        }
    }

    pub fn boot(&self) -> BootState {
        let settings = {
            let _guard = self.settings_lock();
            self.settings.load()
        };
        BootState {
            theme: settings.theme(),
            language: settings.language(),
        }
    }

    /// 창을 만들 때 심는 스크립트 — 값은 JSON 으로만 넣는다(문자열 조립 없음)
    pub fn boot_script(&self) -> String {
        // 두 enum 만 든 구조체라 직렬화는 실패하지 않는다
        let json = serde_json::to_string(&self.boot()).expect("BootState serializes");
        format!(
            "Object.defineProperty(window, '__DOKI_BOOT__', {{ value: Object.freeze({json}) }});"
        )
    }
}
