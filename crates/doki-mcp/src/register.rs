//! Claude 에 보관함 MCP 서버를 등록한다 — Claude Code 는 `claude mcp add --scope user`, Claude 데스크톱은
//! `claude_desktop_config.json` 의 `mcpServers.doki` 만 더하거나 바꾼다(다른 서버 항목은 그대로, 쓰기 전 `.bak`,
//! JSON 을 못 읽으면 건드리지 않는다).
//!
//! 등록하는 실행 파일은 앱 번들 안의 것이 아니라 앱 데이터 폴더에 복사한 고정 경로(`install_launcher`)다 —
//! 앱을 옮기거나 업데이트해도 등록 경로가 그대로이고, 앱이 켜질 때마다 새 판으로 다시 복사한다(`refresh_launcher`).
//! ui-hangul-ignore: 개발자 주석

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Map, Value, json};

/// Claude 쪽 서버 이름
pub const SERVER_NAME: &str = "doki";
/// 시험·특수 설치가 데스크톱 설정 파일 자리를 갈아 끼우는 환경 변수
pub const DESKTOP_CONFIG_ENV: &str = "DOKI_CLAUDE_DESKTOP_CONFIG";

/// 서버 실행 파일 이름 — 앱 번들(앱 실행 파일 옆)과 고정 자리에서 같다
#[cfg(windows)]
pub const SERVER_FILE: &str = "doki-mcp.exe";
#[cfg(not(windows))]
pub const SERVER_FILE: &str = "doki-mcp";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegisterError {
    /// 앱에 실린 서버 실행 파일이 없다(개발 빌드에서 `cargo build -p doki-mcp` 전 등)
    NoServer,
    /// 이 OS 에서 Claude 데스크톱 설정 자리를 모른다
    NoDesktop,
    /// 설정 파일이 JSON 이 아니거나 모양이 다르다 — 건드리지 않았다
    BadConfig(String),
    /// 파일을 쓰지 못했다
    WriteFailed(String),
    /// `claude mcp add` 가 실패했다
    CliFailed(String),
}

/// 등록 항목 — 실행 파일과 보관함 인자
pub fn server_entry(launcher: &Path, vault: &Path) -> Value {
    json!({
        "command": launcher.to_string_lossy(),
        "args": ["--vault", vault.to_string_lossy()],
    })
}

/// 고정 실행 파일 자리 — `<앱 데이터>/mcp/doki-mcp`
pub fn launcher_path(data_dir: &Path) -> PathBuf {
    data_dir.join("mcp").join(SERVER_FILE)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let name = path
        .file_name()
        .map_or("file".into(), |n| n.to_string_lossy());
    let tmp = dir.join(format!(".{name}.doki-tmp"));
    fs::write(&tmp, bytes)?;
    #[cfg(unix)]
    if let Ok(meta) = fs::metadata(path) {
        fs::set_permissions(&tmp, meta.permissions())?;
    }
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// 번들 실행 파일을 고정 자리로 복사한다 — 내용이 같으면 그대로 둔다. 이미 있는 것을 바꾸지 못하면(Windows 에서
/// Claude 가 띄운 서버가 쥐고 있을 때) 옛 판을 그대로 쓰고 다음 실행 때 다시 해 본다
pub fn install_launcher(bundled: &Path, data_dir: &Path) -> Result<PathBuf, RegisterError> {
    let bytes = fs::read(bundled).map_err(|_| RegisterError::NoServer)?;
    let dest = launcher_path(data_dir);
    if fs::read(&dest).is_ok_and(|old| old == bytes) {
        return Ok(dest);
    }
    let write = || -> io::Result<()> {
        write_atomic(&dest, &bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dest, fs::Permissions::from_mode(0o755))?;
        }
        Ok(())
    };
    if let Err(err) = write() {
        if dest.is_file() {
            eprintln!("[doki] could not replace the MCP server, keeping the old one: {err}");
            return Ok(dest);
        }
        return Err(RegisterError::WriteFailed(err.to_string()));
    }
    Ok(dest)
}

/// 앱이 켜질 때 — 한 번이라도 등록했으면(고정 자리에 파일이 있으면) 새 판으로 다시 복사한다. 등록한 적 없으면 아무것도 안 한다
pub fn refresh_launcher(bundled: &Path, data_dir: &Path) -> Result<bool, RegisterError> {
    let dest = launcher_path(data_dir);
    if !dest.exists() {
        return Ok(false);
    }
    let before = fs::read(&dest).ok();
    install_launcher(bundled, data_dir)?;
    Ok(before != fs::read(&dest).ok())
}

/// OS 별 Claude 데스크톱 설정 파일 — `DOKI_CLAUDE_DESKTOP_CONFIG` 가 있으면 그것
pub fn desktop_config_path(env: &BTreeMap<String, String>) -> Option<PathBuf> {
    if let Some(path) = env.get(DESKTOP_CONFIG_ENV).filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(path));
    }
    if cfg!(target_os = "macos") {
        let home = env.get("HOME").filter(|h| !h.is_empty())?;
        return Some(
            Path::new(home).join("Library/Application Support/Claude/claude_desktop_config.json"),
        );
    }
    if cfg!(windows) {
        let appdata = env.get("APPDATA").filter(|h| !h.is_empty())?;
        return Some(
            Path::new(appdata)
                .join("Claude")
                .join("claude_desktop_config.json"),
        );
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopChange {
    Added,
    Replaced,
    Unchanged,
}

/// 데스크톱 설정에 `mcpServers.doki` 를 더하거나 바꾼다 — 다른 키·다른 서버는 그대로, 원래 파일은 `.bak` 로
pub fn register_desktop(config: &Path, entry: &Value) -> Result<DesktopChange, RegisterError> {
    let original = match fs::read(config) {
        Ok(bytes) => Some(bytes),
        Err(err) if err.kind() == io::ErrorKind::NotFound => None,
        Err(err) => return Err(RegisterError::BadConfig(err.to_string())),
    };
    let mut root: Map<String, Value> = match &original {
        None => Map::new(),
        Some(bytes) if bytes.iter().all(u8::is_ascii_whitespace) => Map::new(),
        Some(bytes) => match serde_json::from_slice::<Value>(bytes) {
            Ok(Value::Object(map)) => map,
            Ok(_) => {
                return Err(RegisterError::BadConfig(
                    "the settings are not a JSON object".into(),
                ));
            }
            Err(err) => return Err(RegisterError::BadConfig(err.to_string())),
        },
    };
    let servers = root
        .entry("mcpServers")
        .or_insert_with(|| Value::Object(Map::new()));
    let Value::Object(servers) = servers else {
        return Err(RegisterError::BadConfig(
            "mcpServers is not a JSON object".into(),
        ));
    };
    let change = match servers.get(SERVER_NAME) {
        Some(old) if old == entry => return Ok(DesktopChange::Unchanged),
        Some(_) => DesktopChange::Replaced,
        None => DesktopChange::Added,
    };
    servers.insert(SERVER_NAME.into(), entry.clone());
    let mut text = serde_json::to_string_pretty(&Value::Object(root))
        .map_err(|e| RegisterError::WriteFailed(e.to_string()))?;
    text.push('\n');
    if let Some(bytes) = &original {
        // 처음 고치기 전 원본을 남긴다 — 다음 등록이 이미 고친 파일로 덮지 않는다
        let mut backup = config.as_os_str().to_owned();
        backup.push(".bak");
        let backup = PathBuf::from(backup);
        if !backup.exists() {
            write_atomic(&backup, bytes).map_err(|e| RegisterError::WriteFailed(e.to_string()))?;
        }
    }
    // 설정 파일이 심링크(dotfiles)면 가리키는 파일을 고친다 — 링크를 일반 파일로 바꾸지 않는다
    let target = fs::canonicalize(config).unwrap_or_else(|_| config.to_path_buf());
    write_atomic(&target, text.as_bytes())
        .map_err(|e| RegisterError::WriteFailed(e.to_string()))?;
    Ok(change)
}

/// Claude Code 에 사용자 범위로 등록한다 — 먼저 더해 보고, CLI 가 같은 이름이 이미 있다고 거절할 때만 지우고 다시 단다.
/// 다른 이유로 실패하면 지우지 않는다 — 쓰던 등록을 잃지 않는다
pub fn register_code(
    claude: &Path,
    launcher: &Path,
    vault: &Path,
    env: &BTreeMap<String, String>,
) -> Result<(), RegisterError> {
    let run = |args: &[&std::ffi::OsStr]| {
        Command::new(claude)
            .args(args)
            .env_clear()
            .envs(env)
            .output()
    };
    let add = || {
        run(&[
            "mcp".as_ref(),
            "add".as_ref(),
            "--scope".as_ref(),
            "user".as_ref(),
            SERVER_NAME.as_ref(),
            "--".as_ref(),
            launcher.as_os_str(),
            "--vault".as_ref(),
            vault.as_os_str(),
        ])
        .map_err(|e| RegisterError::CliFailed(e.to_string()))
    };
    let mut out = add()?;
    // Claude Code 의 거절 문구: "MCP server doki already exists in user config"
    if !out.status.success() && cli_text(&out).contains("already exists") {
        let removed = run(&[
            "mcp".as_ref(),
            "remove".as_ref(),
            "--scope".as_ref(),
            "user".as_ref(),
            SERVER_NAME.as_ref(),
        ])
        .is_ok_and(|r| r.status.success());
        if removed {
            out = add()?;
        }
    }
    if out.status.success() {
        Ok(())
    } else {
        Err(RegisterError::CliFailed(format!(
            "{}: {}",
            out.status,
            cli_text(&out)
        )))
    }
}

/// CLI 가 남긴 말 — stderr 가 비면 stdout
fn cli_text(out: &std::process::Output) -> String {
    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if err.is_empty() {
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    } else {
        err
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_launcher_is_copied_once_and_refreshed_only_when_it_was_installed() {
        let tmp = tempfile::tempdir().unwrap();
        let bundled = tmp.path().join("bundled");
        let data = tmp.path().join("data");
        fs::write(&bundled, b"v1").unwrap();
        assert_eq!(refresh_launcher(&bundled, &data), Ok(false));
        assert!(
            !launcher_path(&data).exists(),
            "never registered — nothing copied"
        );
        let dest = install_launcher(&bundled, &data).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"v1");
        // 앱 업데이트 — 번들이 바뀌면 다음 실행 때 같은 자리를 새 판으로
        fs::write(&bundled, b"v2").unwrap();
        assert_eq!(refresh_launcher(&bundled, &data), Ok(true));
        assert_eq!(fs::read(&dest).unwrap(), b"v2");
        assert_eq!(refresh_launcher(&bundled, &data), Ok(false));
        assert_eq!(
            install_launcher(&tmp.path().join("gone"), &data),
            Err(RegisterError::NoServer)
        );
    }
}
