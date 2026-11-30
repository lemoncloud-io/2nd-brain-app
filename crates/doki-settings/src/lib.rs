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

/// 고급 표시 — 기본은 둘 다 꺼짐(`src/shared/ui-prefs.ts`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct UiPrefs {
    pub show_file_extensions: bool,
    pub show_chat_meters: bool,
}

/// settings.json 의 내용 — 모르는 키도 그대로 둔다
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settings(Map<String, Value>);

impl Settings {
    pub fn as_map(&self) -> &Map<String, Value> {
        &self.0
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
        let recents = record_recent_vault(&self.recent_vault_dirs(), dir);
        self.0.insert(
            "vaultDir".into(),
            Value::String(normalize_dir(dir).to_string_lossy().into_owned()),
        );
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
    }
}
