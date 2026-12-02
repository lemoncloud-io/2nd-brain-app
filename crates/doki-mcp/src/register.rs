//! 다른 AI 에 보관함 MCP 서버를 등록·해제하고 지금 등록을 읽는다 — Claude Code 는 `claude mcp add --scope user`
//! (읽기는 `~/.claude.json`), Claude 데스크톱은 `claude_desktop_config.json` 의 `mcpServers.doki` 만 더하거나 바꾸거나 뺀다
//! (다른 서버 항목은 그대로, 쓰기 전 `.bak`, JSON 을 못 읽으면 건드리지 않는다), Codex 는 `codex mcp add|get|remove`.
//!
//! 등록하는 실행 파일은 앱 번들 안의 것이 아니라 앱 데이터 폴더에 복사한 고정 경로(`install_launcher`)다 —
//! 앱을 옮기거나 업데이트해도 등록 경로가 그대로이고, 앱이 켜질 때마다 새 판으로 다시 복사한다(`refresh_launcher`).
//! ui-hangul-ignore: 개발자 주석

use std::collections::BTreeMap;
use std::ffi::OsStr;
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

/// 읽은 데스크톱 설정 — 원래 바이트(백업용)와 JSON 객체
struct DesktopFile {
    original: Option<Vec<u8>>,
    root: Map<String, Value>,
}

/// 데스크톱 설정을 읽는다 — 없거나 비면 빈 객체. 객체가 아니면 건드리지 않게 실패
fn read_desktop(config: &Path) -> Result<DesktopFile, RegisterError> {
    let original = match fs::read(config) {
        Ok(bytes) => Some(bytes),
        Err(err) if err.kind() == io::ErrorKind::NotFound => None,
        Err(err) => return Err(RegisterError::BadConfig(err.to_string())),
    };
    let root = match &original {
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
    Ok(DesktopFile { original, root })
}

/// 데스크톱 설정을 쓴다 — 처음 고치기 전 원본을 `.bak` 로 남기고, 심링크면 가리키는 파일을 고친다
fn write_desktop(
    config: &Path,
    original: Option<&[u8]>,
    root: Map<String, Value>,
) -> Result<(), RegisterError> {
    let mut text = serde_json::to_string_pretty(&Value::Object(root))
        .map_err(|e| RegisterError::WriteFailed(e.to_string()))?;
    text.push('\n');
    if let Some(bytes) = original {
        // 다음 등록이 이미 고친 파일로 덮지 않는다
        let mut backup = config.as_os_str().to_owned();
        backup.push(".bak");
        let backup = PathBuf::from(backup);
        if !backup.exists() {
            write_atomic(&backup, bytes).map_err(|e| RegisterError::WriteFailed(e.to_string()))?;
        }
    }
    // 설정 파일이 심링크(dotfiles)면 링크를 일반 파일로 바꾸지 않는다
    let target = fs::canonicalize(config).unwrap_or_else(|_| config.to_path_buf());
    write_atomic(&target, text.as_bytes()).map_err(|e| RegisterError::WriteFailed(e.to_string()))
}

/// 데스크톱 설정에 `mcpServers.doki` 를 더하거나 바꾼다 — 다른 키·다른 서버는 그대로, 원래 파일은 `.bak` 로
pub fn register_desktop(config: &Path, entry: &Value) -> Result<DesktopChange, RegisterError> {
    let DesktopFile { original, mut root } = read_desktop(config)?;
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
    write_desktop(config, original.as_deref(), root)?;
    Ok(change)
}

/// 데스크톱 설정에서 `mcpServers.doki` 만 뺀다 — 없으면 파일을 건드리지 않고 false
pub fn unregister_desktop(config: &Path) -> Result<bool, RegisterError> {
    let DesktopFile { original, mut root } = read_desktop(config)?;
    let removed = match root.get_mut("mcpServers") {
        Some(Value::Object(servers)) => servers.remove(SERVER_NAME).is_some(),
        _ => false,
    };
    if removed {
        write_desktop(config, original.as_deref(), root)?;
    }
    Ok(removed)
}

/// AI 의 CLI 를 앱이 준 환경으로만 돌린다
fn run_cli(
    cli: &Path,
    args: &[&OsStr],
    env: &BTreeMap<String, String>,
) -> io::Result<std::process::Output> {
    Command::new(cli).args(args).env_clear().envs(env).output()
}

/// Claude Code 에 사용자 범위로 등록한다 — 먼저 더해 보고, CLI 가 같은 이름이 이미 있다고 거절할 때만 지우고 다시 단다.
/// 다른 이유로 실패하면 지우지 않는다 — 쓰던 등록을 잃지 않는다
pub fn register_code(
    claude: &Path,
    launcher: &Path,
    vault: &Path,
    env: &BTreeMap<String, String>,
) -> Result<(), RegisterError> {
    let run = |args: &[&OsStr]| run_cli(claude, args, env);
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
        Err(cli_failed(&out))
    }
}

/// Claude Code 에서 뺀다 — 이미 없으면 그대로 성공
pub fn unregister_code(claude: &Path, env: &BTreeMap<String, String>) -> Result<(), RegisterError> {
    let args: [&OsStr; 5] = [
        "mcp".as_ref(),
        "remove".as_ref(),
        "--scope".as_ref(),
        "user".as_ref(),
        SERVER_NAME.as_ref(),
    ];
    let out = run_cli(claude, &args, env).map_err(|e| RegisterError::CliFailed(e.to_string()))?;
    if out.status.success() || is_absent(&out) {
        Ok(())
    } else {
        Err(cli_failed(&out))
    }
}

/// Codex 에 등록한다 — `codex mcp add` 는 같은 이름을 덮어쓴다(`~/.codex/config.toml` 의 `mcp_servers.doki`)
pub fn register_codex(
    codex: &Path,
    launcher: &Path,
    vault: &Path,
    env: &BTreeMap<String, String>,
) -> Result<(), RegisterError> {
    let args: [&OsStr; 7] = [
        "mcp".as_ref(),
        "add".as_ref(),
        SERVER_NAME.as_ref(),
        "--".as_ref(),
        launcher.as_os_str(),
        "--vault".as_ref(),
        vault.as_os_str(),
    ];
    cli_ok(run_cli(codex, &args, env))
}

/// Codex 에서 뺀다 — Codex 는 없는 이름도 성공으로 끝낸다
pub fn unregister_codex(codex: &Path, env: &BTreeMap<String, String>) -> Result<(), RegisterError> {
    let args: [&OsStr; 3] = ["mcp".as_ref(), "remove".as_ref(), SERVER_NAME.as_ref()];
    cli_ok(run_cli(codex, &args, env))
}

fn cli_ok(out: io::Result<std::process::Output>) -> Result<(), RegisterError> {
    let out = out.map_err(|e| RegisterError::CliFailed(e.to_string()))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(cli_failed(&out))
    }
}

/// 한 AI 에 등록된 모양 — 앱이 연결 칸에 보인다
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Registration {
    /// 그 AI 가 이 컴퓨터에 없다
    NotInstalled,
    /// 등록이 없다
    Absent,
    /// 이 보관함·이 실행 파일로 등록돼 있다
    This,
    /// 다른 보관함이나 다른 실행 파일로 등록돼 있다 — `vault` 는 등록에 적힌 다른 보관함(같은 보관함의 옛 등록이면 None)
    Other { vault: Option<String> },
    /// 설정을 읽지 못했다
    Unreadable(String),
}

/// 등록 항목(`command`·`args`)을 이 실행 파일·보관함과 견준다 — 열린 보관함이 없으면 어떤 등록이든 다른 것
pub fn registration_of(
    entry: Option<&Value>,
    launcher: &Path,
    vault: Option<&Path>,
) -> Registration {
    let Some(entry) = entry else {
        return Registration::Absent;
    };
    let same = vault
        .map(|v| server_entry(launcher, v))
        .is_some_and(|ours| {
            entry.get("command") == ours.get("command") && entry.get("args") == ours.get("args")
        });
    if same {
        return Registration::This;
    }
    let named = entry
        .get("args")
        .and_then(Value::as_array)
        .and_then(|args| {
            let at = args.iter().position(|a| a == "--vault")?;
            args.get(at + 1)?.as_str().map(str::to_string)
        });
    // 같은 보관함인데 실행 파일이 다르면 옛 등록이다 — 보관함 이름 대신 "다시 연결"을 보이게 비운다
    let vault = named.filter(|named| vault.is_none_or(|v| Path::new(named) != v));
    Registration::Other { vault }
}

/// JSON 설정 파일의 `mcpServers.doki` 로 등록을 읽는다 — 파일이 없거나 비면 등록 없음
pub fn file_registration(path: &Path, launcher: &Path, vault: Option<&Path>) -> Registration {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Registration::Absent,
        Err(err) => return Registration::Unreadable(err.to_string()),
    };
    if text.trim().is_empty() {
        return Registration::Absent;
    }
    match serde_json::from_str::<Value>(&text) {
        Ok(root) => registration_of(
            root.get("mcpServers").and_then(|s| s.get(SERVER_NAME)),
            launcher,
            vault,
        ),
        Err(err) => Registration::Unreadable(err.to_string()),
    }
}

/// Claude Code 의 사용자 설정 파일 — `CLAUDE_CONFIG_DIR` 가 있으면 그 안, 없으면 홈의 `.claude.json`
pub fn code_config_path(env: &BTreeMap<String, String>) -> Option<PathBuf> {
    if let Some(dir) = env.get("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return Some(Path::new(dir).join(".claude.json"));
    }
    let home = env
        .get("HOME")
        .or_else(|| env.get("USERPROFILE"))
        .filter(|h| !h.is_empty())?;
    Some(Path::new(home).join(".claude.json"))
}

/// Codex 의 등록 — `codex mcp get doki --json` 의 `transport`
pub fn codex_registration(
    codex: &Path,
    launcher: &Path,
    vault: Option<&Path>,
    env: &BTreeMap<String, String>,
) -> Registration {
    let args: [&OsStr; 4] = [
        "mcp".as_ref(),
        "get".as_ref(),
        SERVER_NAME.as_ref(),
        "--json".as_ref(),
    ];
    let out = match run_cli(codex, &args, env) {
        Ok(out) => out,
        Err(err) => return Registration::Unreadable(err.to_string()),
    };
    if !out.status.success() {
        return if is_absent(&out) {
            Registration::Absent
        } else {
            Registration::Unreadable(cli_text(&out))
        };
    }
    match serde_json::from_slice::<Value>(&out.stdout) {
        Ok(found) => registration_of(found.get("transport"), launcher, vault),
        Err(err) => Registration::Unreadable(err.to_string()),
    }
}

fn cli_failed(out: &std::process::Output) -> RegisterError {
    RegisterError::CliFailed(format!("{}: {}", out.status, cli_text(out)))
}

/// 그 이름의 등록이 없다는 거절 — Claude Code: `No MCP server named "doki" in user scope`,
/// Codex: `No MCP server named 'doki' found.`
fn is_absent(out: &std::process::Output) -> bool {
    cli_text(out).contains("No MCP server named")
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

    #[test]
    fn a_registration_is_this_vault_another_vault_or_absent() {
        let launcher = Path::new("/data/mcp/doki-mcp");
        let vault = Path::new("/v/mine");
        let ours = server_entry(launcher, vault);
        assert_eq!(
            registration_of(None, launcher, Some(vault)),
            Registration::Absent
        );
        assert_eq!(
            registration_of(Some(&ours), launcher, Some(vault)),
            Registration::This
        );
        // Claude Code 는 type·env 를 더해 적는다 — command·args 만 견준다
        let code = json!({"type": "stdio", "command": "/data/mcp/doki-mcp", "args": ["--vault", "/v/mine"], "env": {}});
        assert_eq!(
            registration_of(Some(&code), launcher, Some(vault)),
            Registration::This
        );
        assert_eq!(
            registration_of(Some(&ours), launcher, Some(Path::new("/v/other"))),
            Registration::Other {
                vault: Some("/v/mine".into())
            }
        );
        assert_eq!(
            registration_of(Some(&ours), launcher, None),
            Registration::Other {
                vault: Some("/v/mine".into())
            }
        );
        let old = json!({"command": "/old/doki-mcp", "args": ["--vault", "/v/mine"]});
        assert_eq!(
            registration_of(Some(&old), launcher, Some(vault)),
            Registration::Other { vault: None }
        );
        let foreign = json!({"command": "/x/other-server"});
        assert_eq!(
            registration_of(Some(&foreign), launcher, Some(vault)),
            Registration::Other { vault: None }
        );
    }

    #[test]
    fn the_desktop_registration_is_read_and_removed_without_touching_other_servers() {
        let tmp = tempfile::tempdir().unwrap();
        let launcher = Path::new("/data/mcp/doki-mcp");
        let vault = Path::new("/v/mine");
        let config = tmp.path().join("claude_desktop_config.json");
        assert_eq!(
            file_registration(&config, launcher, Some(vault)),
            Registration::Absent
        );
        assert_eq!(unregister_desktop(&config), Ok(false));
        assert!(!config.exists(), "nothing to remove — no file is made");

        let original = r#"{"theme":"dark","mcpServers":{"other":{"command":"x"}}}"#;
        fs::write(&config, original).unwrap();
        register_desktop(&config, &server_entry(launcher, vault)).unwrap();
        assert_eq!(
            file_registration(&config, launcher, Some(vault)),
            Registration::This
        );

        assert_eq!(unregister_desktop(&config), Ok(true));
        let after: Value = serde_json::from_str(&fs::read_to_string(&config).unwrap()).unwrap();
        assert_eq!(
            after,
            json!({"theme": "dark", "mcpServers": {"other": {"command": "x"}}})
        );
        assert_eq!(
            file_registration(&config, launcher, Some(vault)),
            Registration::Absent
        );
        assert_eq!(unregister_desktop(&config), Ok(false));

        fs::write(&config, "{ broken").unwrap();
        assert!(matches!(
            file_registration(&config, launcher, Some(vault)),
            Registration::Unreadable(_)
        ));
        assert!(matches!(
            unregister_desktop(&config),
            Err(RegisterError::BadConfig(_))
        ));
        assert_eq!(fs::read_to_string(&config).unwrap(), "{ broken");
    }

    #[test]
    fn the_claude_code_settings_follow_its_config_dir() {
        let env = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        assert_eq!(
            code_config_path(&env(&[("HOME", "/Users/a")])),
            Some(PathBuf::from("/Users/a/.claude.json"))
        );
        assert_eq!(
            code_config_path(&env(&[("HOME", "/Users/a"), ("CLAUDE_CONFIG_DIR", "/c")])),
            Some(PathBuf::from("/c/.claude.json"))
        );
        assert_eq!(code_config_path(&env(&[])), None);
    }
}
