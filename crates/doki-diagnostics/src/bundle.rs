//! 진단 정보 묶음(Electron 판 bundle.ts) — 기록 파일 + 앱·설정 요약을 zip 하나로. 사용자가 직접 골라 팀에 보낸다(앱은 보내지 않는다).
//! 설정은 허용 목록만 담는다 — 보관함 경로·GitHub 계정·첫 질문 답·MCP 명령과 env 는 어떤 모양으로도 넣지 않는다.
//! 기록 본문의 보관함 경로는 <vault> 로 바꾼다 — 설정에서 뺀 이름이 기록으로 돌아 들어가지 않게. ui-hangul-ignore: 주석

use std::io::{self, Cursor, Write};
use std::path::PathBuf;
use std::sync::LazyLock;

use doki_settings::Settings;
use regex::Regex;
use serde_json::{Map, Value, json};
use zip::write::SimpleFileOptions;

use crate::redact::{is_windows_path, path_pattern, redact, replace_path};

/// settings.json 은 손으로 고쳤을 수 있다 — 짧은 문자열만 그대로 싣는다
fn short_text(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|s| s.encode_utf16().count() <= 80)
        .map(str::to_string)
}

const PERMISSION_MODES: [&str; 3] = ["ask", "edits", "all"];

/// 진단에 싣는 설정 — 허용 목록만
pub fn pick_settings(settings: &Settings, home: Option<&str>) -> Value {
    let map = settings.as_map();
    let mut out = Map::new();
    if let Some(path) = map.get("claudePath").and_then(Value::as_str) {
        out.insert("claudePath".into(), json!(redact(path, home)));
    }
    let has_vault = map
        .get("vaultDir")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty());
    out.insert("hasVault".into(), json!(has_vault));
    let recent = map
        .get("recentVaultDirs")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    out.insert("recentVaultCount".into(), json!(recent));
    for key in ["theme", "engine", "model", "draftModel"] {
        if let Some(text) = short_text(map.get(key)) {
            out.insert(key.into(), json!(text));
        }
    }
    if map.contains_key("language") {
        out.insert("language".into(), json!(settings.language()));
    }
    if map.contains_key("uiPrefs") {
        out.insert("uiPrefs".into(), json!(settings.ui_prefs()));
    }
    if let Some(raw) = map.get("chatDefaults") {
        let mode = raw
            .get("permissionMode")
            .and_then(Value::as_str)
            .filter(|m| PERMISSION_MODES.contains(m))
            .unwrap_or("ask");
        let user_settings = raw.get("userSettings") != Some(&Value::Bool(false));
        out.insert(
            "chatDefaults".into(),
            json!({ "permissionMode": mode, "userSettings": user_settings }),
        );
    }
    if let Some(servers) = map.get("mcpServers").and_then(Value::as_array) {
        let picked: Vec<Value> = servers
            .iter()
            .filter_map(Value::as_object)
            .map(|server| {
                json!({
                    "name": short_text(server.get("name")).unwrap_or_else(|| "?".into()),
                    "kind": short_text(server.get("kind")).unwrap_or_else(|| "?".into()),
                    "enabled": server.get("enabled") == Some(&Value::Bool(true)),
                })
            })
            .collect();
        out.insert("mcpServers".into(), Value::Array(picked));
    }
    Value::Object(out)
}

/// 보관함 경로 패턴 — 기록에는 이미 홈이 ~ 로 줄어 있다. 원래 모양과 줄인 모양 둘 다, 긴 것부터.
/// 홈과 같은 규칙(구분자 모양·Windows 대소문자)으로 맞춘다
pub fn vault_forms(vaults: &[String], home: Option<&str>) -> Vec<Regex> {
    let windows = home.is_some_and(is_windows_path);
    let lower = |text: &str| {
        if windows {
            text.to_lowercase()
        } else {
            text.to_string()
        }
    };
    let mut forms: Vec<String> = Vec::new();
    for dir in vaults.iter().filter(|d| d.chars().count() > 1) {
        forms.push(dir.clone());
        if let Some(home) = home
            && lower(dir).starts_with(&lower(home))
            && let Some(rest) = dir.get(home.len()..)
        {
            forms.push(format!("~{rest}"));
        }
    }
    forms.sort_by_key(|f| std::cmp::Reverse(f.chars().count()));
    forms
        .iter()
        .map(|form| path_pattern(form, windows || is_windows_path(form)))
        .collect()
}

static LINE_BREAK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("\r\n|[\r\n\u{2028}\u{2029}]").expect("line break"));

/// 줄마다 가린다 — redact 는 한 줄 상한에서 자르므로 파일 통째로 넘기면 앞부분만 남는다.
/// 정규식의 . 이 멈추는 줄 끝(\r·U+2028·U+2029)에서도 나눠 한 줄 안에 다른 줄이 숨지 않게
pub fn redact_lines(text: &str, home: Option<&str>, vaults: &[Regex]) -> String {
    LINE_BREAK
        .split(text)
        .map(|line| {
            vaults.iter().fold(redact(line, home), |out, form| {
                replace_path(&out, form, "<vault>")
            })
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 묶음에 넣을 기록 파일 하나
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// 기록 파일을 하나씩 읽는다 — 회전 중 사라진 파일은 건너뛰고, 못 읽은 파일은 이름·이유를 돌려준다
pub fn read_logs(files: &[PathBuf]) -> (Vec<LogEntry>, Vec<(String, String)>) {
    let mut logs = Vec::new();
    let mut unreadable = Vec::new();
    for path in files {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        match std::fs::read(path) {
            Ok(bytes) => logs.push(LogEntry { name, bytes }),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => unreadable.push((name, err.to_string())),
        }
    }
    (logs, unreadable)
}

/// 기록은 쓸 때 이미 가렸다 — 그 뒤에 알게 된 비밀(설정에 새로 넣은 MCP env)·보관함 경로까지 한 번 더 가린다
pub fn build_zip(
    logs: &[LogEntry],
    info: &Value,
    home: Option<&str>,
    vaults: &[String],
) -> io::Result<Vec<u8>> {
    let forms = vault_forms(vaults, home);
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut put = |name: &str, text: String| -> io::Result<()> {
        zip.start_file(name, options).map_err(io::Error::other)?;
        zip.write_all(text.as_bytes())
    };
    for log in logs {
        put(
            &log.name,
            redact_lines(&String::from_utf8_lossy(&log.bytes), home, &forms),
        )?;
    }
    let info = serde_json::to_string_pretty(info).map_err(io::Error::other)?;
    put("diagnostics.json", redact_lines(&info, home, &forms))?;
    let cursor = zip.finish().map_err(io::Error::other)?;
    Ok(cursor.into_inner())
}
