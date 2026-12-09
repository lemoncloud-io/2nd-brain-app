//! 사용자 설정 — 앱 데이터 폴더의 `settings.json` 하나가 단일 출처다(Electron 판 `src/main/settings.ts` 를 옮긴 것).
//! 파일은 JSON 객체 그대로 들고 다닌다 — 이 크레이트가 아직 모르는 키(다른 슬라이스가 쓰는 설정)를 저장하며 지우지 않게.
//! 값은 읽을 때마다 정규화한다: 손으로 고친 파일·옛 형식·렌더러 입력을 믿지 않는다. ui-hangul-ignore: 주석

use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use specta::Type;

pub const SETTINGS_FILE: &str = "settings.json";

/// 최근 보관함 목록 길이 — 맨 앞이 가장 최근(`RECENT_VAULT_LIMIT`)
pub const RECENT_VAULT_LIMIT: usize = 10;

/// 첫 질문 답의 글자 수 상한 — 한 줄 목표다(`PURPOSE_ANSWER_LIMIT`)
pub const PURPOSE_ANSWER_LIMIT: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Ko,
    En,
}

/// 고급 표시 — 파일 형식은 기본으로 보이고 채팅 사용량 숫자는 꺼짐(`src/shared/ui-prefs.ts` 와 같은 기본값)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct UiPrefs {
    pub show_file_extensions: bool,
    pub show_chat_meters: bool,
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self {
            show_file_extensions: true,
            show_chat_meters: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum EngineKind {
    Claude,
    Codex,
    /// pi 코딩 에이전트 — provider 는 pi 가 정한다(로그인·API 키·확장)
    Pi,
    /// OpenCode — provider 는 opencode 가 정한다
    Opencode,
}

impl EngineKind {
    pub const ALL: [Self; 4] = [Self::Claude, Self::Codex, Self::Pi, Self::Opencode];

    /// [`EngineKind::name`] 의 거꾸로 — 모르는 이름은 None
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// 실행 파일 이름
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Pi => "pi",
            Self::Opencode => "opencode",
        }
    }

    /// 사람이 읽는 이름(문구 인자)
    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "Codex",
            Self::Pi => "pi",
            Self::Opencode => "OpenCode",
        }
    }

    /// 사용자가 실행 파일을 직접 가리키는 환경 변수
    pub fn override_env(self) -> &'static str {
        match self {
            Self::Claude => "CLAUDE_CLI_PATH",
            Self::Codex => "CODEX_CLI_PATH",
            Self::Pi => "PI_CLI_PATH",
            Self::Opencode => "OPENCODE_CLI_PATH",
        }
    }

    /// 모델이 `provider/model` 꼴이고 목록을 CLI 에서 읽는 엔진(pi·opencode) — 별명 목록이 없다
    pub fn lists_models(self) -> bool {
        matches!(self, Self::Pi | Self::Opencode)
    }

    /// 채팅에서 고를 수 있는 생각 깊이(effort) — CLI 가 받는 값 그대로라 이 목록 밖은 저장하지 않는다.
    /// 렌더러 `EFFORT_LEVELS`(src/shared/engine-settings.ts)와 같다.
    /// claude `--effort` · codex `model_reasoning_effort` · pi `set_thinking_level` · opencode 기본 provider 의 `variant`
    pub fn effort_levels(self) -> &'static [&'static str] {
        match self {
            Self::Claude => &["low", "medium", "high", "xhigh", "max"],
            Self::Codex => &["low", "medium", "high", "xhigh"],
            Self::Pi => &["off", "minimal", "low", "medium", "high", "xhigh", "max"],
            Self::Opencode => &["minimal", "low", "medium", "high", "xhigh", "max"],
        }
    }
}

/// 엔진 설정 — 어떤 CLI 로 돌고 어떤 모델 하나를 쓸지. 모델이 없으면 CLI 기본, 초안 모델이 없으면 위 모델과 같다.
/// effort 는 채팅의 생각 깊이 — 없으면 CLI 기본
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EngineSettings {
    pub engine: EngineKind,
    pub model: Option<String>,
    pub draft_model: Option<String>,
    pub effort: Option<String>,
}

/// 렌더러가 보낸 엔진 설정 — 믿지 않고 [`normalize_engine_settings`] 로 정리한다
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EngineSettingsInput {
    pub engine: Option<String>,
    pub model: Option<String>,
    pub draft_model: Option<String>,
    pub effort: Option<String>,
}

/// 모델 이름은 CLI 인자로 간다 — `-` 로 시작하면 플래그로 읽힐 수 있어 받지 않는다. 공백도 받지 않는다.
/// `/` 로 나눈 조각마다 영문·숫자로 시작, 이후 영문·숫자·`.`·`_`·`:`·`-`·`[`·`]`
/// (예: sonnet, claude-opus-5[1m], gpt-5.1-codex, pi·opencode 의 `ollama/qwen3:4b`). 빈 조각·`..` 같은 경로 꼴은 받지 않는다
pub fn is_valid_model_name(value: &str) -> bool {
    value.split('/').all(|segment| {
        let mut chars = segment.chars();
        chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
            && chars.all(|c| {
                c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '-' | '[' | ']')
            })
    })
}

fn model_of(value: Option<&Value>) -> Option<String> {
    let trimmed = value?.as_str()?.trim();
    is_valid_model_name(trimmed).then(|| trimmed.to_string())
}

/// settings.json·렌더러 입력을 정리한다 — 모르는 엔진은 claude, 쓸 수 없는 모델은 지정 없음.
/// 옛 설정(용도별 `models`)만 있으면 채팅 모델을 이어받는다. 초안 모델이 위 모델과 같으면 지운다(`shared/engine-settings.ts`)
pub fn normalize_engine_settings(raw: &Value) -> EngineSettings {
    let engine = raw
        .get("engine")
        .and_then(Value::as_str)
        .and_then(EngineKind::from_name)
        .unwrap_or(EngineKind::Claude);
    let legacy = raw
        .get("models")
        .filter(|m| m.is_object())
        .and_then(|m| m.get("chat"));
    let model = model_of(raw.get("model")).or_else(|| model_of(legacy));
    let draft_model = model_of(raw.get("draftModel")).filter(|d| Some(d) != model.as_ref());
    // 그 엔진의 단계만 — 엔진을 바꾼 뒤 남은 옛 단계(codex 에 max)도 여기서 떨어진다
    let effort = raw
        .get("effort")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|e| engine.effort_levels().contains(e))
        .map(str::to_string);
    EngineSettings {
        engine,
        model,
        draft_model,
        effort,
    }
}

/// 채팅 권한 모드 — 질문마다 따라가는 기본값(ask = 물어보기 · edits = 파일 고치기는 바로 · all = 전부 바로)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum ChatDefaultsMode {
    #[default]
    Ask,
    Edits,
    All,
}

impl ChatDefaultsMode {
    /// 모르는 값은 물어보기다(`chatPermissionModeOf`)
    fn of(raw: Option<&str>) -> Self {
        match raw {
            Some("edits") => Self::Edits,
            Some("all") => Self::All,
            _ => Self::Ask,
        }
    }
}

/// 채팅 기본값 — 권한 모드와 내 Claude 설정 같이 쓰기(`chatDefaults`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChatDefaults {
    pub permission_mode: ChatDefaultsMode,
    /// 이 PC 의 Claude 설정도 채팅이 읽는다 — false 일 때만 끈다
    pub user_settings: bool,
}

impl Default for ChatDefaults {
    fn default() -> Self {
        Self {
            permission_mode: ChatDefaultsMode::Ask,
            user_settings: true,
        }
    }
}

/// 화면이 보낸 일부 값 — 칸마다 자기 값만 보내 다른 칸이 고친 값을 덮지 않는다
#[derive(Debug, Clone, Default, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct ChatDefaultsPatch {
    pub permission_mode: Option<String>,
    pub user_settings: Option<bool>,
}

/// 저장된 값을 거른다 — 모르는 모드는 물어보기로, 내 설정은 false 일 때만 끈다(`normalizeChatDefaults`)
pub fn normalize_chat_defaults(raw: Option<&Value>) -> ChatDefaults {
    ChatDefaults {
        permission_mode: ChatDefaultsMode::of(
            raw.and_then(|v| v.get("permissionMode"))
                .and_then(Value::as_str),
        ),
        user_settings: raw.and_then(|v| v.get("userSettings")) != Some(&Value::Bool(false)),
    }
}

/// settings.json 의 내용 — 모르는 키도 그대로 둔다
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settings(Map<String, Value>);

impl Settings {
    pub fn as_map(&self) -> &Map<String, Value> {
        &self.0
    }

    pub fn engine_settings(&self) -> EngineSettings {
        normalize_engine_settings(&Value::Object(self.0.clone()))
    }

    /// 정리해 저장하고 저장된 값을 돌려준다. 옛 용도별 `models` 는 걷어 낸다 — 남겨 두면 model 을 비웠을 때 옛 채팅 모델이 되살아난다
    pub fn set_engine_settings(&mut self, input: &EngineSettingsInput) -> EngineSettings {
        let raw = serde_json::to_value(input).unwrap_or(Value::Null);
        let next = normalize_engine_settings(&raw);
        self.0.remove("models");
        self.0.insert(
            "engine".into(),
            Value::String(next.engine.name().to_string()),
        );
        for (key, value) in [
            ("model", &next.model),
            ("draftModel", &next.draft_model),
            ("effort", &next.effort),
        ] {
            match value {
                Some(v) => {
                    self.0.insert(key.into(), Value::String(v.clone()));
                }
                None => {
                    self.0.remove(key);
                }
            }
        }
        next
    }

    /// 로그인을 띄운 Claude CLI 경로 — 다음에 찾을 때 맨 먼저 본다
    pub fn claude_path(&self) -> Option<String> {
        self.0
            .get("claudePath")
            .and_then(Value::as_str)
            .filter(|p| !p.is_empty())
            .map(str::to_string)
    }

    pub fn set_claude_path(&mut self, path: &str) {
        self.0
            .insert("claudePath".into(), Value::String(path.into()));
    }

    /// 채팅·선택 영역 고치기가 쓰는 MCP 서버(정리는 doki-engine `normalize_mcp_servers`)
    pub fn mcp_servers_raw(&self) -> Option<&Value> {
        self.0.get("mcpServers")
    }

    /// 정리를 마친 목록을 옛 키(`mcpServers`)로 저장한다
    pub fn set_mcp_servers_raw(&mut self, servers: Value) {
        self.0.insert("mcpServers".into(), servers);
    }

    /// 다크가 아니면 라이트 — Electron 판 `setTheme` 핸들러와 같은 판정
    pub fn theme(&self) -> Theme {
        match self.0.get("theme").and_then(Value::as_str) {
            Some("dark") => Theme::Dark,
            _ => Theme::Light,
        }
    }

    pub fn set_theme(&mut self, theme: Theme) {
        self.0.insert("theme".into(), to_value(theme));
    }

    /// 개발자 모드 — 상세 기록(debug)·개발자 도구. true 일 때만 켜진다
    pub fn developer_mode(&self) -> bool {
        self.0.get("developerMode") == Some(&Value::Bool(true))
    }

    pub fn set_developer_mode(&mut self, on: bool) {
        self.0.insert("developerMode".into(), Value::Bool(on));
    }

    /// 모르는 값은 한국어(`normalizeLanguage`)
    pub fn language(&self) -> Language {
        match self.0.get("language").and_then(Value::as_str) {
            Some("en") => Language::En,
            _ => Language::Ko,
        }
    }

    pub fn set_language(&mut self, language: Language) {
        self.0.insert("language".into(), to_value(language));
    }

    /// boolean 이 아닌 칸은 기본값, 모르는 키는 떨군다(`normalizeUiPrefs`)
    pub fn ui_prefs(&self) -> UiPrefs {
        normalize_ui_prefs(self.0.get("uiPrefs"))
    }

    pub fn set_ui_prefs(&mut self, prefs: UiPrefs) {
        self.0.insert("uiPrefs".into(), to_value(prefs));
    }

    pub fn chat_defaults(&self) -> ChatDefaults {
        normalize_chat_defaults(self.0.get("chatDefaults"))
    }

    /// 저장된 값 위에 보낸 칸만 얹어 정리해 저장하고 저장된 값을 돌려준다(`updateChatDefaults`)
    pub fn update_chat_defaults(&mut self, patch: &ChatDefaultsPatch) -> ChatDefaults {
        let saved = self.chat_defaults();
        let next = ChatDefaults {
            permission_mode: match &patch.permission_mode {
                Some(mode) => ChatDefaultsMode::of(Some(mode)),
                None => saved.permission_mode,
            },
            user_settings: patch.user_settings.unwrap_or(saved.user_settings),
        };
        self.0.insert("chatDefaults".into(), to_value(next));
        next
    }

    /// 마지막으로 연 보관함 — 문자열이 아니거나 비었으면 없다
    pub fn vault_dir(&self) -> Option<PathBuf> {
        self.0
            .get("vaultDir")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
    }

    /// 최근에 연 보관함 — 문자열만, 맨 앞이 가장 최근
    pub fn recent_vault_dirs(&self) -> Vec<String> {
        self.0
            .get("recentVaultDirs")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 이 보관함을 연 것으로 남긴다 — 마지막 보관함 + 최근 목록 맨 앞
    pub fn open_vault_dir(&mut self, dir: &Path) {
        self.0.insert(
            "vaultDir".into(),
            Value::String(normalize_dir(dir).to_string_lossy().into_owned()),
        );
        self.record_recent_vault_dir(dir);
    }

    /// 최근 목록 맨 앞에만 둔다 — 마지막 보관함(vaultDir)은 그대로(새 창으로 연 보관함)
    pub fn record_recent_vault_dir(&mut self, dir: &Path) {
        let recents = record_recent_vault(&self.recent_vault_dirs(), dir);
        self.0.insert(
            "recentVaultDirs".into(),
            Value::Array(recents.into_iter().map(Value::String).collect()),
        );
    }

    pub fn onboarding_purpose(&self) -> Option<String> {
        self.0
            .get("onboardingPurpose")
            .and_then(Value::as_str)
            .map(str::to_string)
    }

    /// 정규화해 저장하고 저장된 값을 돌려준다 — 빈 답은 키를 지운다
    pub fn set_onboarding_purpose(&mut self, raw: &str) -> Option<String> {
        let text = normalize_onboarding_purpose(raw);
        match &text {
            Some(value) => {
                self.0
                    .insert("onboardingPurpose".into(), Value::String(value.clone()));
            }
            None => {
                self.0.remove("onboardingPurpose");
            }
        }
        text
    }

    /// 첫 실행에 만들었지만 아직 받지 못한 저장소(`owner/name`) — 다시 누르면 새로 만들지 않고 이것을 받는다
    pub fn onboarding_repo(&self) -> Option<String> {
        self.0
            .get("onboardingRepo")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }

    pub fn set_onboarding_repo(&mut self, repo: Option<&str>) {
        match repo {
            Some(repo) => {
                self.0
                    .insert("onboardingRepo".into(), Value::String(repo.to_string()));
            }
            None => {
                self.0.remove("onboardingRepo");
            }
        }
    }
}

fn to_value<T: Serialize>(value: T) -> Value {
    // 위 타입들은 문자열·bool 로만 직렬화된다 — 실패할 길이 없다
    serde_json::to_value(value).unwrap_or(Value::Null)
}

pub fn normalize_ui_prefs(raw: Option<&Value>) -> UiPrefs {
    let flag = |key: &str| raw.and_then(|v| v.get(key)).and_then(Value::as_bool);
    let defaults = UiPrefs::default();
    UiPrefs {
        show_file_extensions: flag("showFileExtensions").unwrap_or(defaults.show_file_extensions),
        show_chat_meters: flag("showChatMeters").unwrap_or(defaults.show_chat_meters),
    }
}

/// 절대경로로, `.`·`..`·꼬리 구분자를 접는다(Node `path.resolve` 와 같다) — 같은 폴더가 두 표기로 갈라지지 않게
pub fn normalize_dir(dir: &Path) -> PathBuf {
    let abs = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
    let mut out = PathBuf::new();
    for part in abs.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// 같은 보관함인지 가르는 열쇠 — macOS·Windows 파일 시스템이 대소문자를 가리지 않아 소문자로(`normalizeVaultKey`)
pub fn normalize_vault_key(dir: &Path) -> String {
    normalize_dir(dir).to_string_lossy().to_lowercase()
}

/// 최근 보관함 기록 — 맨 앞에 쌓고 같은 폴더는 하나로 합친다(`recordRecentVault`)
pub fn record_recent_vault(recents: &[String], dir: &Path) -> Vec<String> {
    let key = normalize_vault_key(dir);
    let mut out = vec![normalize_dir(dir).to_string_lossy().into_owned()];
    out.extend(
        recents
            .iter()
            .filter(|entry| normalize_vault_key(Path::new(entry)) != key)
            .cloned(),
    );
    out.truncate(RECENT_VAULT_LIMIT);
    out
}

/// 줄바꿈·연속 공백은 한 칸으로, 앞뒤 공백을 떼고 상한에서 자른다. 비면 None(`normalizeOnboardingPurpose`)
pub fn normalize_onboarding_purpose(raw: &str) -> Option<String> {
    let folded = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let text: String = folded.chars().take(PURPOSE_ANSWER_LIMIT).collect();
    let text = text.trim_end().to_string();
    (!text.is_empty()).then_some(text)
}

/// 앱 데이터 폴더의 settings.json 을 읽고 쓴다
#[derive(Debug, Clone)]
pub struct SettingsStore {
    dir: PathBuf,
}

impl SettingsStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn file(&self) -> PathBuf {
        self.dir.join(SETTINGS_FILE)
    }

    /// 부팅·읽기용 — 읽지 못하면 이번 읽기만 기본값으로 계속한다(앱 시작을 막지 않는다). 파일은 건드리지 않는다
    pub fn load(&self) -> Settings {
        self.try_load().unwrap_or_else(|err| {
            eprintln!(
                "[doki-settings] read {} failed, using defaults: {err}",
                self.file().display()
            );
            Settings::default()
        })
    }

    /// 없으면 빈 설정. 깨진 파일(JSON 이 아니거나 객체가 아님)만 지우지 않고 `.corrupt-<ms>-<pid>` 로 옮겨 두고 빈 설정 —
    /// 다음 저장이 증거를 덮어쓰지 않게. 읽기 오류(권한·잠금·I/O)는 멀쩡한 파일일 수 있어 옮기지 않고 오류로 돌려준다
    pub fn try_load(&self) -> io::Result<Settings> {
        let file = self.file();
        let bytes = match fs::read(&file) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Settings::default()),
            Err(err) => return Err(err),
        };
        // UTF-8 이 아닌 내용(찢긴 쓰기·쓰레기)도 깨진 파일이다 — 읽기 오류로 두면 저장이 영영 막힌다
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(Value::Object(map)) => Ok(Settings(map)),
            _ => {
                self.quarantine(&file)?;
                Ok(Settings::default())
            }
        }
    }

    fn quarantine(&self, file: &Path) -> io::Result<()> {
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or_default();
        let aside = file.with_file_name(format!(
            "{SETTINGS_FILE}.corrupt-{millis}-{}",
            std::process::id()
        ));
        eprintln!(
            "[doki-settings] corrupt {} moved to {}",
            file.display(),
            aside.display()
        );
        fs::rename(file, aside)
    }

    /// 같은 폴더의 임시 파일에 쓴 뒤 바꿔 넣는다 — 쓰다 죽어도 반쯤 쓴 settings.json 이 남지 않는다
    pub fn save(&self, settings: &Settings) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let mut text = serde_json::to_string_pretty(&settings.0).map_err(io::Error::other)?;
        text.push('\n');
        let tmp = self
            .dir
            .join(format!(".{SETTINGS_FILE}.{}.tmp", std::process::id()));
        let written = (|| {
            let mut out = fs::File::create(&tmp)?;
            out.write_all(text.as_bytes())?;
            // 바꿔 넣기 전에 디스크까지 — 전원이 나가도 빈 settings.json 이 남지 않게
            out.sync_all()?;
            fs::rename(&tmp, self.file())
        })();
        if written.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        written
    }

    /// 읽고 고치고 쓴다 — 고친 뒤의 설정을 돌려준다. 읽지 못하면 쓰지 않는다(기본값으로 덮어 다른 키를 잃지 않게)
    pub fn update<T>(&self, change: impl FnOnce(&mut Settings) -> T) -> io::Result<T> {
        let mut settings = self.try_load()?;
        let out = change(&mut settings);
        self.save(&settings)?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn purpose_folds_whitespace_and_cuts_at_the_limit() {
        assert_eq!(normalize_onboarding_purpose("   "), None);
        assert_eq!(
            normalize_onboarding_purpose("  여행\n\n계획   세우기 ").as_deref(),
            Some("여행 계획 세우기")
        );
        let long = "가".repeat(PURPOSE_ANSWER_LIMIT + 5);
        assert_eq!(
            normalize_onboarding_purpose(&long),
            Some("가".repeat(PURPOSE_ANSWER_LIMIT))
        );
    }

    #[test]
    fn recent_vaults_put_the_latest_first_and_merge_the_same_folder() {
        let a = Path::new("/v/A");
        let mut recents = record_recent_vault(&[], a);
        recents = record_recent_vault(&recents, Path::new("/v/b"));
        // 대소문자·꼬리 구분자·`.` 가 달라도 같은 폴더
        recents = record_recent_vault(&recents, Path::new("/v/./a/"));
        assert_eq!(recents.len(), 2);
        assert_eq!(
            normalize_vault_key(Path::new(&recents[0])),
            normalize_vault_key(a)
        );
        let many: Vec<String> = (0..20).map(|i| format!("/v/{i}")).collect();
        assert_eq!(record_recent_vault(&many, a).len(), RECENT_VAULT_LIMIT);
        let mut settings = Settings::default();
        settings.open_vault_dir(Path::new("/v/x/../y"));
        assert_eq!(settings.vault_dir(), Some(normalize_dir(Path::new("/v/y"))));
        assert_eq!(settings.recent_vault_dirs().len(), 1);
    }

    #[test]
    fn ui_prefs_keep_only_booleans() {
        let raw =
            serde_json::json!({ "showFileExtensions": true, "showChatMeters": "yes", "x": 1 });
        assert_eq!(
            normalize_ui_prefs(Some(&raw)),
            UiPrefs {
                show_file_extensions: true,
                show_chat_meters: false
            }
        );
        assert_eq!(normalize_ui_prefs(None), UiPrefs::default());
        assert!(UiPrefs::default().show_file_extensions);
        assert!(!UiPrefs::default().show_chat_meters);
    }
}
#[cfg(test)]
mod engine_settings_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pi_and_opencode_are_kept_with_provider_models() {
        for (raw, kind) in [("pi", EngineKind::Pi), ("opencode", EngineKind::Opencode)] {
            let s = normalize_engine_settings(
                &serde_json::json!({"engine": raw, "model": "ollama/qwen3:4b"}),
            );
            assert_eq!(s.engine, kind);
            assert_eq!(s.model.as_deref(), Some("ollama/qwen3:4b"));
        }
    }

    #[test]
    fn model_names_take_provider_segments_but_not_paths_or_flags() {
        for ok in [
            "sonnet",
            "claude-opus-5[1m]",
            "gpt-5.1-codex",
            "ollama/qwen3:4b",
            "cursor/claude-4.5-sonnet",
            "openrouter/meta/llama-4",
        ] {
            assert!(is_valid_model_name(ok), "{ok}");
        }
        for bad in [
            "", "-x", "a b", "/x", "x/", "a//b", "../x", "a/../b", "a/./b", "a/-b", "x;y", "$(x)",
        ] {
            assert!(!is_valid_model_name(bad), "{bad}");
        }
    }

    #[test]
    fn unknown_engines_become_claude_and_bad_models_are_dropped() {
        let s = normalize_engine_settings(
            &json!({"engine": "gpt", "model": "-rm", "draftModel": "a b"}),
        );
        assert_eq!(
            s,
            EngineSettings {
                engine: EngineKind::Claude,
                model: None,
                draft_model: None,
                effort: None
            }
        );
        let s = normalize_engine_settings(
            &json!({"engine": "codex", "model": " gpt-5.1-codex ", "draftModel": "claude-opus-5[1m]"}),
        );
        assert_eq!(s.engine, EngineKind::Codex);
        assert_eq!(s.model.as_deref(), Some("gpt-5.1-codex"));
        assert_eq!(s.draft_model.as_deref(), Some("claude-opus-5[1m]"));
    }

    #[test]
    fn the_old_per_use_models_give_the_chat_model_and_a_same_draft_model_is_dropped() {
        let s = normalize_engine_settings(&json!({"models": {"chat": "opus", "ingest": "haiku"}}));
        assert_eq!(s.model.as_deref(), Some("opus"));
        let s = normalize_engine_settings(&json!({"model": "sonnet", "draftModel": "sonnet"}));
        assert_eq!(s.draft_model, None);
    }

    #[test]
    fn saving_drops_the_old_models_and_empty_values() {
        let mut settings = Settings(
            json!({"models": {"chat": "opus"}, "draftModel": "haiku", "other": 1})
                .as_object()
                .unwrap()
                .clone(),
        );
        let saved = settings.set_engine_settings(&EngineSettingsInput {
            engine: Some("codex".into()),
            model: Some("gpt-5".into()),
            draft_model: None,
            effort: None,
        });
        assert_eq!(saved.engine, EngineKind::Codex);
        assert_eq!(
            Value::Object(settings.as_map().clone()),
            json!({"engine": "codex", "model": "gpt-5", "other": 1})
        );
        assert_eq!(settings.engine_settings(), saved);
    }

    #[test]
    fn effort_is_kept_only_when_the_engine_has_that_level() {
        let s = normalize_engine_settings(&json!({"engine": "claude", "effort": " max "}));
        assert_eq!(s.effort.as_deref(), Some("max"));
        // codex 에는 max 가 없다 — 엔진을 바꾼 뒤 남은 값도 같은 판정으로 떨어진다
        let s = normalize_engine_settings(&json!({"engine": "codex", "effort": "max"}));
        assert_eq!(s.effort, None);
        let s = normalize_engine_settings(&json!({"engine": "pi", "effort": "off"}));
        assert_eq!(s.effort.as_deref(), Some("off"));
        for bad in [json!("--model=x"), json!("High"), json!(""), json!(3)] {
            let s = normalize_engine_settings(&json!({"engine": "claude", "effort": bad}));
            assert_eq!(s.effort, None, "{bad}");
        }
    }

    #[test]
    fn effort_is_saved_and_cleared_and_old_files_without_it_still_read() {
        let s = normalize_engine_settings(&json!({"engine": "claude", "model": "opus"}));
        assert_eq!(s.effort, None);
        let mut settings = Settings(Map::new());
        let input = |effort: Option<&str>| EngineSettingsInput {
            engine: Some("opencode".into()),
            effort: effort.map(str::to_string),
            ..EngineSettingsInput::default()
        };
        settings.set_engine_settings(&input(Some("high")));
        assert_eq!(settings.as_map().get("effort"), Some(&json!("high")));
        settings.set_engine_settings(&input(None));
        assert_eq!(settings.as_map().get("effort"), None);
    }

    #[test]
    fn every_engine_has_an_effort_level_list() {
        for kind in EngineKind::ALL {
            let levels = kind.effort_levels();
            assert!(levels.contains(&"high"), "{kind:?}");
            assert!(levels.iter().all(|l| !l.starts_with('-')));
        }
    }
}
