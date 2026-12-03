//! 계정의 남은 여유 — CLI 가 이미 넣어 둔 토큰으로 사용량 엔드포인트에 한 번 묻는다(Electron 판 `usage-service.ts`).
//! 경계는 이 파일이다: 안에서는 자격증명을 만지고, 밖으로는 비율과 시각만 나간다. 토큰은 메모리에만 있고
//! 로그·IPC·디스크로 나가지 않는다(PRODUCT.md § Naming) — [`Token`] 은 직렬화도 Debug 출력도 하지 않는다.
//! ui-hangul-ignore: 개발자 주석

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;
use specta::Type;
use tokio::sync::watch;

// 설정으로 빼지 않는다 — 자격증명이 가는 주소는 코드에 박혀 있어야 한다
const USAGE_URL: &str = "https://api.anthropic.com/oauth/usage";
const KEYCHAIN_SERVICE: &str = "Claude Code-credentials";
/// 느린 망에서 지표 줄이 영영 안 뜨지 않게 — 참조 구현도 3초
pub const TIMEOUT: Duration = Duration::from_secs(3);
pub const CACHE: Duration = Duration::from_secs(60);

/// 모델별 주간 한도 — 이름은 응답이 주는 표시 이름 그대로
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ScopedUsage {
    pub name: String,
    pub percent: i32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AccountUsage {
    /// 5시간 창에서 쓴 비율(0~100)
    pub five_hour: Option<i32>,
    /// 7일 창에서 쓴 비율(0~100)
    pub seven_day: Option<i32>,
    pub five_hour_resets_at: Option<String>,
    pub seven_day_resets_at: Option<String>,
    pub scoped: Vec<ScopedUsage>,
}

/// 자격증명 — 직렬화하지 않고 Debug 에도 값을 내지 않는다
pub struct Token(String);

impl Token {
    pub fn new(value: String) -> Self {
        Self(value)
    }

    fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(..)")
    }
}

/// `.claudeAiOauth.accessToken` — 그 밖의 필드는 보지 않는다
pub fn token_in(raw: &str) -> Option<Token> {
    let parsed: Value = serde_json::from_str(raw.trim()).ok()?;
    let token = parsed.get("claudeAiOauth")?.get("accessToken")?.as_str()?;
    (!token.is_empty()).then(|| Token(token.to_string()))
}

fn percent_in(value: Option<&Value>) -> Option<i32> {
    let v = value?.as_f64().filter(|v| v.is_finite())?;
    // 비율이라 i32 범위 안이다 — 넘는 값은 잘린다
    #[allow(clippy::cast_possible_truncation)]
    Some(v.round() as i32)
}

fn iso_in(value: Option<&Value>) -> Option<String> {
    value?
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// 응답 모양이 바뀌어도 읽을 수 있는 만큼만 — 파싱 실패를 오류로 올리지 않는다
pub fn parse_usage(body: &Value) -> AccountUsage {
    if !body.is_object() {
        return AccountUsage::default();
    }
    let window = |k: &str| body.get(k).filter(|v| v.is_object());
    let five = window("five_hour");
    let seven = window("seven_day");
    let scoped = body
        .get("limits")
        .and_then(Value::as_array)
        .map(|limits| {
            limits
                .iter()
                .filter(|l| l.get("kind").and_then(Value::as_str) == Some("weekly_scoped"))
                .filter_map(|l| {
                    let name = l
                        .get("scope")
                        .and_then(|s| s.get("model"))
                        .and_then(|m| m.get("display_name"))
                        .and_then(Value::as_str)
                        .filter(|n| !n.is_empty())?;
                    Some(ScopedUsage {
                        name: name.to_string(),
                        percent: percent_in(l.get("percent"))?,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    AccountUsage {
        five_hour: percent_in(five.and_then(|w| w.get("utilization"))),
        seven_day: percent_in(seven.and_then(|w| w.get("utilization"))),
        five_hour_resets_at: iso_in(five.and_then(|w| w.get("resets_at"))),
        seven_day_resets_at: iso_in(seven.and_then(|w| w.get("resets_at"))),
        scoped,
    }
}

/// 자격증명과 엔드포인트 — 테스트는 가짜를 꽂는다. 둘 다 막히는 호출이라 블로킹 스레드에서 부른다
pub trait UsageSource: Send + Sync {
    fn read_token(&self) -> Option<Token>;
    /// (상태 코드, 본문) — 망 오류는 Err
    fn ask(&self, token: &Token) -> Result<(u16, Value), String>;
}

/// 읽기 하나 — 401·403 은 토큰이 갈린 것이다. 한 번만 다시 읽고, 읽기 전체에 시간 예산 하나
fn fetch_once(source: &dyn UsageSource, budget: Duration) -> AccountUsage {
    let started = Instant::now();
    for attempt in 0..2 {
        if attempt > 0 && started.elapsed() > budget {
            break;
        }
        let Some(token) = source.read_token() else {
            return AccountUsage::default();
        };
        let Ok((status, body)) = source.ask(&token) else {
            return AccountUsage::default();
        };
        if status == 401 || status == 403 {
            continue;
        }
        if !(200..300).contains(&status) {
            return AccountUsage::default();
        }
        return parse_usage(&body);
    }
    AccountUsage::default()
}

#[derive(Default)]
struct State {
    cached: Option<(AccountUsage, Instant)>,
    in_flight: Option<watch::Receiver<Option<AccountUsage>>>,
}

/// 읽는 창구 하나 — 60초 캐시와 겹친 요청 합치기. 실패도 같은 길이로 기억한다(만료 토큰이 무한 재조회가 되지 않게).
/// 실패의 결과는 언제나 빈 사용량이다 — 여유 칸은 조용히 빠지는 쪽이 맞다(보조 정보)
pub struct UsageReader {
    source: Arc<dyn UsageSource>,
    state: Arc<Mutex<State>>,
    cache: Duration,
    budget: Duration,
}

impl UsageReader {
    pub fn new(source: Arc<dyn UsageSource>) -> Self {
        Self::with_times(source, CACHE, TIMEOUT)
    }

    pub fn with_times(source: Arc<dyn UsageSource>, cache: Duration, budget: Duration) -> Self {
        Self {
            source,
            state: Arc::new(Mutex::new(State::default())),
            cache,
            budget,
        }
    }

    /// `fresh` = 사람이 다시 보기를 눌렀다 — 기억을 건너뛴다. 이미 나가 있는 요청에는 그대로 붙는다
    pub async fn read(&self, fresh: bool) -> AccountUsage {
        let mut rx = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            if !fresh
                && let Some((usage, at)) = &state.cached
                && at.elapsed() < self.cache
            {
                return usage.clone();
            }
            match &state.in_flight {
                Some(rx) => rx.clone(),
                None => {
                    let (tx, rx) = watch::channel(None);
                    state.in_flight = Some(rx.clone());
                    let source = Arc::clone(&self.source);
                    let shared = Arc::clone(&self.state);
                    let budget = self.budget;
                    tokio::spawn(async move {
                        let usage = tokio::task::spawn_blocking(move || {
                            fetch_once(source.as_ref(), budget)
                        })
                        .await
                        .unwrap_or_default();
                        {
                            let mut state = shared.lock().unwrap_or_else(PoisonError::into_inner);
                            state.cached = Some((usage.clone(), Instant::now()));
                            state.in_flight = None;
                        }
                        let _ = tx.send(Some(usage));
                    });
                    rx
                }
            }
        };
        match rx.wait_for(Option::is_some).await {
            Ok(usage) => usage.clone().unwrap_or_default(),
            Err(_) => AccountUsage::default(),
        }
    }
}

/// 사용자 PC 의 Claude Code 자격증명 — macOS 는 Keychain 먼저, 그다음(다른 OS 는 처음부터) 설정 폴더의 파일
pub struct ClaudeCredentials {
    /// `CLAUDE_CONFIG_DIR` 또는 `~/.claude`
    pub config_dir: Option<PathBuf>,
}

/// 끝나지 않는 `security` 를 기다리지 않는다
fn run_with_timeout(mut cmd: Command, timeout: Duration) -> Option<String> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut out = String::new();
                if status.success() {
                    use std::io::Read;
                    child.stdout.take()?.read_to_string(&mut out).ok()?;
                    return Some(out);
                }
                return None;
            }
            Ok(None) if started.elapsed() < timeout => {
                std::thread::sleep(Duration::from_millis(20))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

impl UsageSource for ClaudeCredentials {
    fn read_token(&self) -> Option<Token> {
        if cfg!(target_os = "macos") {
            let mut cmd = Command::new("security");
            cmd.args(["find-generic-password", "-s", KEYCHAIN_SERVICE, "-w"]);
            if let Some(token) = run_with_timeout(cmd, TIMEOUT).and_then(|out| token_in(&out)) {
                return Some(token);
            }
        }
        let file = self.config_dir.as_ref()?.join(".credentials.json");
        token_in(&std::fs::read_to_string(file).ok()?)
    }

    fn ask(&self, token: &Token) -> Result<(u16, Value), String> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .http_status_as_error(false)
            .build()
            .into();
        let mut response = agent
            .get(USAGE_URL)
            .header("accept", "application/json")
            .header("anthropic-beta", "oauth-2025-04-20")
            .header("authorization", &format!("Bearer {}", token.expose()))
            .header("user-agent", "claude-code/2.1.11")
            .call()
            // 오류 문구에 요청 머리(토큰)가 실리지 않게 종류만
            .map_err(|e| e.to_string())?;
        let status = response.status().as_u16();
        let body = if (200..300).contains(&status) {
            response
                .body_mut()
                .read_json::<Value>()
                .unwrap_or(Value::Null)
        } else {
            Value::Null
        };
        Ok((status, body))
    }
}
