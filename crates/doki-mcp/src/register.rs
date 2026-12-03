//! 다른 AI 에 보관함 MCP 서버를 등록·해제하고 지금 등록을 읽는다 — Claude Code 는 `claude mcp add --scope user`
//! (읽기는 `~/.claude.json`), Claude 데스크톱은 `claude_desktop_config.json` 의 `mcpServers` 에서 이 보관함 항목만 더하거나
//! 바꾸거나 뺀다(다른 서버 항목은 그대로, 쓰기 전 `.bak`, JSON 을 못 읽으면 건드리지 않는다), Codex 는 `codex mcp add|list|remove`.
//!
//! 보관함마다 따로 등록한다 — 이름은 `doki-<폴더>-<경로 해시>`(`server_name`), 어느 항목이 이 보관함인지는 이름이 아니라
//! 실행 파일 이름(`doki-mcp`)과 `--vault` 인자로 찾는다(`linked`). 그래서 옛 판이 `doki` 한 이름으로 단 등록도 이 보관함의 것으로 읽고 고친다.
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

/// 등록 이름 머리 — 보관함마다 `doki-…`
pub const NAME_PREFIX: &str = "doki";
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

/// 보관함 등록 이름 — `doki-<폴더 이름 영숫자>-<경로 해시 6자리>`. 폴더 이름에 영숫자가 없으면(한글 이름) `doki-<해시>`.
/// 같은 이름의 두 폴더도 경로가 달라 이름이 겹치지 않고, 같은 보관함은 몇 번을 달아도 같은 이름이다.
/// Claude 의 도구 이름(`mcp__<이름>__read_document`) 64자 상한 안에 들게 폴더 부분은 20자까지
pub fn server_name(vault: &Path) -> String {
    let folder = vault
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mut slug = String::new();
    for c in folder.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug: String = slug.chars().take(20).collect();
    let slug = slug.trim_end_matches('-');
    // FNV-1a — 판이 바뀌어도 같은 값(std 해시는 보장하지 않는다)
    let hash = vault
        .to_string_lossy()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        })
        & 0xff_ffff;
    if slug.is_empty() {
        format!("{NAME_PREFIX}-{hash:06x}")
    } else {
        format!("{NAME_PREFIX}-{slug}-{hash:06x}")
    }
}

/// 이 보관함을 가리키는 등록 하나 — `current` 는 지금 실행 파일로 단 것(아니면 옛 판·개발 빌드가 단 것)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Linked {
    pub name: String,
    pub current: bool,
}

/// 등록 목록(`이름 → {command, args}`)에서 이 보관함을 가리키는 doki 등록을 찾는다 — 실행 파일 이름이 `doki-mcp` 이고
/// `--vault` 가 이 보관함인 것. 다른 보관함·다른 서버는 건드리지 않게 빠진다
pub fn linked(servers: &Map<String, Value>, launcher: &Path, vault: &Path) -> Vec<Linked> {
    let ours = server_entry(launcher, vault);
    servers
        .iter()
        .filter(|(_, entry)| {
            let command = entry.get("command").and_then(Value::as_str);
            let is_doki = command
                .and_then(|c| Path::new(c).file_name())
                .is_some_and(|n| n == SERVER_FILE);
            is_doki && vault_of(entry).is_some_and(|v| Path::new(&v) == vault)
        })
        .map(|(name, entry)| Linked {
            name: name.clone(),
            current: entry.get("command") == ours.get("command")
                && entry.get("args") == ours.get("args"),
        })
        .collect()
}

/// 등록에 적힌 보관함(`--vault` 다음 인자)
fn vault_of(entry: &Value) -> Option<String> {
    let args = entry.get("args")?.as_array()?;
    let at = args.iter().position(|a| a == "--vault")?;
    args.get(at + 1)?.as_str().map(str::to_string)
}

/// 이 보관함을 등록할 이름 — 이미 지금 실행 파일로 달려 있으면 None(할 일 없음), 옛 등록이 있으면 그 이름을 고쳐 쓴다
pub fn name_to_write(
    servers: &Map<String, Value>,
    launcher: &Path,
    vault: &Path,
) -> Option<String> {
    let found = linked(servers, launcher, vault);
    if found.iter().any(|l| l.current) {
        return None;
    }
    Some(
        found
            .into_iter()
            .next()
            .map_or_else(|| server_name(vault), |l| l.name),
    )
}

/// 데스크톱 설정의 `mcpServers` — 없으면 만든다. 객체가 아니면 건드리지 않게 실패
fn desktop_servers(
    root: &mut Map<String, Value>,
) -> Result<&mut Map<String, Value>, RegisterError> {
    match root
        .entry("mcpServers")
        .or_insert_with(|| Value::Object(Map::new()))
    {
        Value::Object(servers) => Ok(servers),
        _ => Err(RegisterError::BadConfig(
            "mcpServers is not a JSON object".into(),
        )),
    }
}

/// 데스크톱 설정에 이 보관함 항목을 더하거나 고친다 — 다른 키·다른 서버(다른 보관함 포함)는 그대로, 원래 파일은 `.bak` 로
pub fn register_desktop(
    config: &Path,
    launcher: &Path,
    vault: &Path,
) -> Result<DesktopChange, RegisterError> {
    let DesktopFile { original, mut root } = read_desktop(config)?;
    let servers = desktop_servers(&mut root)?;
    let Some(name) = name_to_write(servers, launcher, vault) else {
        return Ok(DesktopChange::Unchanged);
    };
    let change = if servers.contains_key(&name) {
        DesktopChange::Replaced
    } else {
        DesktopChange::Added
    };
    servers.insert(name, server_entry(launcher, vault));
    write_desktop(config, original.as_deref(), root)?;
    Ok(change)
}

/// 데스크톱 설정에서 이 보관함 항목만 뺀다 — 없으면 파일을 건드리지 않고 false
pub fn unregister_desktop(
    config: &Path,
    launcher: &Path,
    vault: &Path,
) -> Result<bool, RegisterError> {
    let DesktopFile { original, mut root } = read_desktop(config)?;
    let removed = match root.get_mut("mcpServers") {
        Some(Value::Object(servers)) => {
            let mut any = false;
            for l in linked(servers, launcher, vault) {
                any |= servers.remove(&l.name).is_some();
            }
            any
        }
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

/// Claude Code 에 사용자 범위로 이 보관함을 단다 — 이미 지금 실행 파일로 달려 있으면 false. 설정 파일을 못 읽으면 새 이름으로 단다(CLI 가 파일을 고친다)
pub fn register_code(
    claude: &Path,
    launcher: &Path,
    vault: &Path,
    env: &BTreeMap<String, String>,
) -> Result<bool, RegisterError> {
    let servers = code_servers(env).unwrap_or_default();
    let Some(name) = name_to_write(&servers, launcher, vault) else {
        return Ok(false);
    };
    add_code(claude, &name, launcher, vault, env).map(|()| true)
}

/// `name` 을 단다 — 먼저 더해 보고, CLI 가 같은 이름이 이미 있다고 거절할 때만 지우고 다시 단다.
/// 다른 이유로 실패하면 지우지 않는다 — 쓰던 등록을 잃지 않는다
fn add_code(
    claude: &Path,
    name: &str,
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
            name.as_ref(),
            "--".as_ref(),
            launcher.as_os_str(),
            "--vault".as_ref(),
            vault.as_os_str(),
        ])
        .map_err(|e| RegisterError::CliFailed(e.to_string()))
    };
    let mut out = add()?;
    // Claude Code 의 거절 문구: "MCP server doki-… already exists in user config"
    if !out.status.success() && cli_text(&out).contains("already exists") {
        let removed = run(&[
            "mcp".as_ref(),
            "remove".as_ref(),
            "--scope".as_ref(),
            "user".as_ref(),
            name.as_ref(),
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

/// Claude Code 에서 이 보관함을 가리키는 이름을 모두 뺀다 — 이미 없으면 그대로 성공, 목록을 못 읽으면 아무것도 지우지 않는다
pub fn unregister_code(
    claude: &Path,
    launcher: &Path,
    vault: &Path,
    env: &BTreeMap<String, String>,
) -> Result<(), RegisterError> {
    let servers = code_servers(env).map_err(RegisterError::BadConfig)?;
    linked(&servers, launcher, vault)
        .iter()
        .try_for_each(|l| remove_code(claude, &l.name, env))
}

fn remove_code(
    claude: &Path,
    name: &str,
    env: &BTreeMap<String, String>,
) -> Result<(), RegisterError> {
    let args: [&OsStr; 5] = [
        "mcp".as_ref(),
        "remove".as_ref(),
        "--scope".as_ref(),
        "user".as_ref(),
        name.as_ref(),
    ];
    let out = run_cli(claude, &args, env).map_err(|e| RegisterError::CliFailed(e.to_string()))?;
    if out.status.success() || is_absent(&out) {
        Ok(())
    } else {
        Err(cli_failed(&out))
    }
}

/// Codex 에 이 보관함을 단다 — 이미 지금 실행 파일로 달려 있으면 false. `codex mcp add` 는 같은 이름을 덮어쓴다
/// (`~/.codex/config.toml` 의 `mcp_servers.<name>`)
pub fn register_codex(
    codex: &Path,
    launcher: &Path,
    vault: &Path,
    env: &BTreeMap<String, String>,
) -> Result<bool, RegisterError> {
    let servers = codex_servers(codex, env).unwrap_or_default();
    let Some(name) = name_to_write(&servers, launcher, vault) else {
        return Ok(false);
    };
    let args: [&OsStr; 7] = [
        "mcp".as_ref(),
        "add".as_ref(),
        name.as_ref(),
        "--".as_ref(),
        launcher.as_os_str(),
        "--vault".as_ref(),
        vault.as_os_str(),
    ];
    cli_ok(run_cli(codex, &args, env)).map(|()| true)
}

/// Codex 에서 이 보관함을 가리키는 이름을 모두 뺀다 — Codex 는 없는 이름도 성공으로 끝낸다. 목록을 못 읽으면 아무것도 지우지 않는다
pub fn unregister_codex(
    codex: &Path,
    launcher: &Path,
    vault: &Path,
    env: &BTreeMap<String, String>,
) -> Result<(), RegisterError> {
    let servers = codex_servers(codex, env).map_err(RegisterError::CliFailed)?;
    linked(&servers, launcher, vault).iter().try_for_each(|l| {
        let args: [&OsStr; 3] = ["mcp".as_ref(), "remove".as_ref(), l.name.as_ref()];
        cli_ok(run_cli(codex, &args, env))
    })
}

fn cli_ok(out: io::Result<std::process::Output>) -> Result<(), RegisterError> {
    let out = out.map_err(|e| RegisterError::CliFailed(e.to_string()))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(cli_failed(&out))
    }
}

/// 한 AI 에 이 보관함이 등록된 모양 — 앱이 연결 칸에 보인다
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Registration {
    /// 그 AI 가 이 컴퓨터에 없다
    NotInstalled,
    /// 이 보관함 등록이 없다(다른 보관함 등록은 상관없다)
    Absent,
    /// 이 보관함·지금 실행 파일로 등록돼 있다
    This,
    /// 이 보관함 등록이 옛 실행 파일을 가리킨다 — 다시 달면 고친다
    Stale,
    /// 설정을 읽지 못했다
    Unreadable(String),
}

/// 읽은 등록 목록에서 이 보관함의 모양 — 열린 보관함이 없으면 등록 없음
pub fn registration(
    servers: Result<Map<String, Value>, String>,
    launcher: &Path,
    vault: Option<&Path>,
) -> Registration {
    let servers = match servers {
        Ok(servers) => servers,
        Err(detail) => return Registration::Unreadable(detail),
    };
    let Some(vault) = vault else {
        return Registration::Absent;
    };
    let found = linked(&servers, launcher, vault);
    if found.iter().any(|l| l.current) {
        Registration::This
    } else if found.is_empty() {
        Registration::Absent
    } else {
        Registration::Stale
    }
}

/// JSON 설정 파일의 `mcpServers` — 파일이 없거나 비면 빈 목록
pub fn read_servers(path: &Path) -> Result<Map<String, Value>, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(err) => return Err(err.to_string()),
    };
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    let mut root = serde_json::from_str::<Value>(&text).map_err(|e| e.to_string())?;
    match root.get_mut("mcpServers").map(Value::take) {
        Some(Value::Object(servers)) => Ok(servers),
        _ => Ok(Map::new()),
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

/// Claude Code 의 사용자 범위 등록 목록 — 설정 파일 자리를 모르면 빈 목록
pub fn code_servers(env: &BTreeMap<String, String>) -> Result<Map<String, Value>, String> {
    code_config_path(env).map_or(Ok(Map::new()), |path| read_servers(&path))
}

/// Codex 의 등록 목록 — `codex mcp list --json` 의 `[{name, transport: {command, args}}]` 를 `이름 → transport` 로
pub fn codex_servers(
    codex: &Path,
    env: &BTreeMap<String, String>,
) -> Result<Map<String, Value>, String> {
    let args: [&OsStr; 3] = ["mcp".as_ref(), "list".as_ref(), "--json".as_ref()];
    let out = run_cli(codex, &args, env).map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(cli_text(&out));
    }
    let list = serde_json::from_slice::<Value>(&out.stdout).map_err(|e| e.to_string())?;
    Ok(list
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let name = item.get("name")?.as_str()?;
            Some((name.to_string(), item.get("transport")?.clone()))
        })
        .collect())
}

fn cli_failed(out: &std::process::Output) -> RegisterError {
    RegisterError::CliFailed(format!("{}: {}", out.status, cli_text(out)))
}

/// 그 이름의 등록이 없다는 거절 — Claude Code: `No MCP server named "doki-…" in user scope`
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
    fn each_vault_gets_its_own_stable_name() {
        let a = server_name(Path::new("/Users/a/My Wiki"));
        assert!(a.starts_with("doki-my-wiki-"), "{a}");
        assert_eq!(a, server_name(Path::new("/Users/a/My Wiki")));
        // 같은 폴더 이름, 다른 자리 — 이름이 겹치지 않는다
        assert_ne!(a, server_name(Path::new("/Users/b/My Wiki")));
        // 한글 이름은 해시만
        let ko = server_name(Path::new("/Users/a/내 보관함"));
        assert_eq!(ko.len(), "doki-".len() + 6, "{ko}");
        let long = server_name(Path::new("/v/a-very-long-folder-name-for-notes-and-more"));
        assert!(long.len() <= "doki-".len() + 20 + 7, "{long}");
        assert!(
            long.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
            "{long}"
        );
    }

    #[test]
    fn a_registration_is_found_by_its_vault_not_its_name() {
        // Windows 실행 파일 이름은 `.exe` 로 끝난다 — 등록 판정이 그 이름을 본다
        let launcher = &Path::new("/data/mcp").join(SERVER_FILE);
        let vault = Path::new("/v/mine");
        let servers = |pairs: Value| pairs.as_object().unwrap().clone();
        let state = |s: Value, v: Option<&Path>| registration(Ok(servers(s)), launcher, v);
        assert_eq!(state(json!({}), Some(vault)), Registration::Absent);
        // 옛 판의 `doki` 한 이름도, 새 이름도 이 보관함이면 이 보관함의 것. Claude Code 는 type·env 를 더해 적는다
        let code = json!({"type": "stdio", "command": launcher.to_string_lossy(), "args": ["--vault", "/v/mine"], "env": {}});
        assert_eq!(
            state(json!({ "doki": code }), Some(vault)),
            Registration::This
        );
        assert_eq!(
            state(
                json!({ "doki-mine-1": server_entry(launcher, vault) }),
                Some(vault)
            ),
            Registration::This
        );
        // 다른 보관함 등록만 있으면 이 보관함은 등록 없음 — 그 등록은 그 보관함의 것으로 남는다
        let other = json!({ "doki-other": server_entry(launcher, Path::new("/v/other")) });
        assert_eq!(state(other.clone(), Some(vault)), Registration::Absent);
        assert_eq!(state(other, None), Registration::Absent);
        // 같은 보관함인데 실행 파일이 옛 자리면 고칠 등록
        let old = json!({"doki": {"command": format!("/old/{SERVER_FILE}"), "args": ["--vault", "/v/mine/"]}});
        assert_eq!(state(old.clone(), Some(vault)), Registration::Stale);
        assert_eq!(
            name_to_write(&servers(old), launcher, vault),
            Some("doki".to_string())
        );
        // 이름이 같아도 doki 실행 파일이 아니면 남의 것
        let foreign =
            json!({"doki": {"command": "/x/other-server", "args": ["--vault", "/v/mine"]}});
        assert_eq!(state(foreign.clone(), Some(vault)), Registration::Absent);
        assert_eq!(
            name_to_write(&servers(foreign), launcher, vault),
            Some(server_name(vault))
        );
        assert!(matches!(
            registration(Err("bad".into()), launcher, Some(vault)),
            Registration::Unreadable(_)
        ));
    }

    #[test]
    fn the_desktop_registration_is_per_vault_and_leaves_other_servers() {
        let tmp = tempfile::tempdir().unwrap();
        // Windows 실행 파일 이름은 `.exe` 로 끝난다 — 등록 판정이 그 이름을 본다
        let launcher = &Path::new("/data/mcp").join(SERVER_FILE);
        let mine = Path::new("/v/mine");
        let team = Path::new("/v/team");
        let config = tmp.path().join("claude_desktop_config.json");
        let state = |vault: &Path| registration(read_servers(&config), launcher, Some(vault));
        assert_eq!(state(mine), Registration::Absent);
        assert_eq!(unregister_desktop(&config, launcher, mine), Ok(false));
        assert!(!config.exists(), "nothing to remove — no file is made");

        let original = r#"{"theme":"dark","mcpServers":{"other":{"command":"x"}}}"#;
        fs::write(&config, original).unwrap();
        assert_eq!(
            register_desktop(&config, launcher, mine),
            Ok(DesktopChange::Added)
        );
        assert_eq!(
            register_desktop(&config, launcher, team),
            Ok(DesktopChange::Added)
        );
        assert_eq!(
            register_desktop(&config, launcher, mine),
            Ok(DesktopChange::Unchanged)
        );
        assert_eq!(state(mine), Registration::This);
        assert_eq!(state(team), Registration::This);

        assert_eq!(unregister_desktop(&config, launcher, mine), Ok(true));
        let after: Value = serde_json::from_str(&fs::read_to_string(&config).unwrap()).unwrap();
        assert_eq!(
            after,
            json!({"theme": "dark", "mcpServers": {
                "other": {"command": "x"},
                server_name(team): server_entry(launcher, team)
            }})
        );
        assert_eq!(state(mine), Registration::Absent);
        assert_eq!(state(team), Registration::This);

        fs::write(&config, "{ broken").unwrap();
        assert!(matches!(state(mine), Registration::Unreadable(_)));
        assert!(matches!(
            unregister_desktop(&config, launcher, mine),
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
