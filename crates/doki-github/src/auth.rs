//! GitHub 로그인 — device flow. 사용자는 앱이 보여 준 여덟 글자를 브라우저에 넣고 승인만 한다
//! (Electron 판 `github/device-auth.ts`). 비밀번호도 토큰도 손으로 만들지 않는다. client_secret 은 쓰지 않는다(public client).
//! 토큰은 OS 키체인(macOS Keychain·Windows 자격 증명 관리자)에만 두고 평문 파일로는 쓰지 않는다 — Electron 판 safeStorage 자리.
//! ui-hangul-ignore: 개발자 주석

use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;

use crate::Endpoints;
use crate::api::{TIMEOUT, post_form};

/// repo = 비공개 저장소 올리기·받기·PR. read:org = 팀 저장소를 만들 조직 목록
pub const SCOPE: &str = "repo read:org";
const GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";

/// 토큰 보관 — 앱은 키체인, 시험은 메모리
pub trait TokenStore: Send + Sync {
    fn read(&self) -> Option<String>;
    /// None = 지운다
    fn write(&self, token: Option<&str>) -> Result<(), String>;
}

/// 메모리에만 — 시험과 키체인을 쓸 수 없는 OS
#[derive(Default)]
pub struct MemoryStore(Mutex<Option<String>>);

impl MemoryStore {
    pub fn with(token: &str) -> Self {
        Self(Mutex::new(Some(token.into())))
    }
}

impl TokenStore for MemoryStore {
    fn read(&self) -> Option<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn write(&self, token: Option<&str>) -> Result<(), String> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = token.map(str::to_string);
        Ok(())
    }
}

/// OS 키체인 — 다른 사용자·다른 기계에서는 못 읽는다(없는 것과 같다). 개발 빌드는 서명이 달라 재승인 창이 뜰 수 있다
#[cfg(any(target_os = "macos", windows))]
pub struct KeychainStore {
    service: String,
    account: String,
}

#[cfg(any(target_os = "macos", windows))]
impl KeychainStore {
    pub fn new(service: &str) -> Self {
        Self {
            service: service.into(),
            account: "github-token".into(),
        }
    }

    fn entry(&self) -> Option<keyring::Entry> {
        keyring::Entry::new(&self.service, &self.account).ok()
    }
}

#[cfg(any(target_os = "macos", windows))]
impl TokenStore for KeychainStore {
    fn read(&self) -> Option<String> {
        self.entry()?.get_password().ok().filter(|t| !t.is_empty())
    }

    fn write(&self, token: Option<&str>) -> Result<(), String> {
        let entry = self
            .entry()
            .ok_or_else(|| "keychain unavailable".to_string())?;
        match token {
            Some(token) => entry.set_password(token).map_err(|e| e.to_string()),
            None => match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(err) => Err(err.to_string()),
            },
        }
    }
}

/// 로그인하지 못한 이유 — 문장은 렌더러 사전 `githubMain.*`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum AuthFailure {
    Denied,
    Expired,
    OrgBlocked,
    SlowDown,
    Unfinished { code: String },
    NoCode,
    Unreachable,
    StartFirst,
}

/// GitHub 가 돌려주는 실패 코드 → 종류
pub fn auth_failure(error: &str) -> AuthFailure {
    match error {
        "access_denied" => AuthFailure::Denied,
        "expired_token" => AuthFailure::Expired,
        "device_flow_disabled" | "unauthorized_client" => AuthFailure::OrgBlocked,
        "slow_down" => AuthFailure::SlowDown,
        other => AuthFailure::Unfinished { code: other.into() },
    }
}

/// 화면에 보여 줄 코드와 주소
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AuthStart {
    pub user_code: String,
    pub verification_uri: String,
}

struct Pending {
    device_code: String,
    interval: Duration,
    expires_at: Instant,
}

fn text(body: &Value, key: &str) -> Option<String> {
    body.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// 숫자 또는 숫자 글자 — GitHub 는 숫자, 폼 응답은 글자일 수 있다
fn seconds(body: &Value, key: &str, fallback: u64) -> u64 {
    match body.get(key) {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(fallback),
        Some(Value::String(s)) => s.parse().unwrap_or(fallback),
        _ => fallback,
    }
}

pub struct DeviceAuth {
    endpoints: Endpoints,
    store: RwLock<Arc<dyn TokenStore>>,
    /// 키체인을 매 git 마다 읽지 않는다 — 처음 읽은 값을 쥐고 쓸 때 바꾼다
    cached: Mutex<Option<Option<String>>>,
    pending: Mutex<Option<Arc<Mutex<Pending>>>>,
}

impl DeviceAuth {
    pub fn new(endpoints: Endpoints, store: Arc<dyn TokenStore>) -> Self {
        Self {
            endpoints,
            store: RwLock::new(store),
            cached: Mutex::new(None),
            pending: Mutex::new(None),
        }
    }

    pub fn endpoints(&self) -> &Endpoints {
        &self.endpoints
    }

    /// 보관 자리를 바꾼다(앱 시작 때 키체인으로) — 쥐고 있던 값은 버린다
    pub fn set_store(&self, store: Arc<dyn TokenStore>) {
        *self.store.write().unwrap_or_else(PoisonError::into_inner) = store;
        *self.cached.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    fn store(&self) -> Arc<dyn TokenStore> {
        self.store
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// 지금 토큰 — 없으면 None
    pub fn token(&self) -> Option<String> {
        let mut cached = self.cached.lock().unwrap_or_else(PoisonError::into_inner);
        if cached.is_none() {
            *cached = Some(self.store().read());
        }
        cached.clone().flatten()
    }

    fn remember(&self, token: Option<&str>) -> Result<(), String> {
        let written = self.store().write(token);
        // 키체인에 못 두어도 이번 실행 동안은 로그인돼 있다
        *self.cached.lock().unwrap_or_else(PoisonError::into_inner) =
            Some(token.map(str::to_string));
        written
    }

    /// 코드를 받는다 — 사람이 브라우저에서 승인하는 동안 앱은 그대로 쓸 수 있다
    pub fn start(&self) -> Result<AuthStart, AuthFailure> {
        let url = format!("{}/login/device/code", self.endpoints.web);
        let body = post_form(
            &url,
            &[
                ("client_id", self.endpoints.client_id.as_str()),
                ("scope", SCOPE),
            ],
            TIMEOUT,
        )
        .map_err(|_| AuthFailure::Unreachable)?
        .body;
        if let Some(error) = text(&body, "error") {
            return Err(auth_failure(&error));
        }
        let (Some(device_code), Some(user_code), Some(verification_uri)) = (
            text(&body, "device_code"),
            text(&body, "user_code"),
            text(&body, "verification_uri"),
        ) else {
            return Err(AuthFailure::NoCode);
        };
        *self.pending.lock().unwrap_or_else(PoisonError::into_inner) =
            Some(Arc::new(Mutex::new(Pending {
                device_code,
                interval: Duration::from_secs(seconds(&body, "interval", 5)),
                expires_at: Instant::now() + Duration::from_secs(seconds(&body, "expires_in", 900)),
            })));
        Ok(AuthStart {
            user_code,
            verification_uri,
        })
    }

    /// 이 로그인이 아직 기다리는 것이면 지우고 true — 그새 로그아웃·새 로그인이 지웠으면 false
    fn clear_pending(&self, which: &Arc<Mutex<Pending>>) -> bool {
        let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        let ours = pending.as_ref().is_some_and(|p| Arc::ptr_eq(p, which));
        if ours {
            *pending = None;
        }
        ours
    }

    fn still_pending(&self, which: &Arc<Mutex<Pending>>) -> bool {
        self.pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|p| Arc::ptr_eq(p, which))
    }

    /// 사람이 승인할 때까지 기다린다(블로킹 — 부르는 쪽이 따로 띄운다). 토큰은 보관하고 화면에는 보내지 않는다
    pub fn finish(&self) -> Result<(), AuthFailure> {
        let Some(now) = self
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
        else {
            return Err(AuthFailure::StartFirst);
        };
        let url = format!("{}/login/oauth/access_token", self.endpoints.web);
        loop {
            let (device_code, expired) = {
                let p = now.lock().unwrap_or_else(PoisonError::into_inner);
                (p.device_code.clone(), Instant::now() > p.expires_at)
            };
            if expired {
                self.clear_pending(&now);
                return Err(AuthFailure::Expired);
            }
            let body = match post_form(
                &url,
                &[
                    ("client_id", self.endpoints.client_id.as_str()),
                    ("device_code", device_code.as_str()),
                    ("grant_type", GRANT),
                ],
                TIMEOUT,
            ) {
                Ok(reply) => reply.body,
                Err(_) => {
                    self.clear_pending(&now);
                    return Err(AuthFailure::Unreachable);
                }
            };
            if let Some(token) = text(&body, "access_token") {
                // 기다리는 사이 로그아웃했으면 나중에 승인돼도 다시 로그인하지 않는다
                if !self.clear_pending(&now) {
                    return Err(AuthFailure::StartFirst);
                }
                // 키체인에 두지 못해도 이번 실행 동안은 로그인돼 있다 — 다음 실행에 다시 로그인한다(Electron 판도 같다)
                if let Err(err) = self.remember(Some(&token)) {
                    eprintln!("[doki] could not keep the GitHub token in the keychain: {err}");
                }
                return Ok(());
            }
            let error = text(&body, "error").unwrap_or_else(|| "unknown".into());
            if error != "authorization_pending" && error != "slow_down" {
                self.clear_pending(&now);
                return Err(auth_failure(&error));
            }
            let wait = {
                let mut p = now.lock().unwrap_or_else(PoisonError::into_inner);
                // slow_down 은 간격을 5초 늘리라는 뜻이다
                if error == "slow_down" {
                    p.interval += Duration::from_secs(5);
                }
                p.interval
            };
            std::thread::sleep(wait);
            if !self.still_pending(&now) {
                return Err(AuthFailure::StartFirst);
            }
        }
    }

    pub fn sign_out(&self) -> Result<(), String> {
        *self.pending.lock().unwrap_or_else(PoisonError::into_inner) = None;
        self.remember(None)
    }
}
