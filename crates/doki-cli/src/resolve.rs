//! CLI 실행 파일 찾기·짧게 돌리기 — Dock 최소 PATH 와 Windows(PATHEXT·npm .cmd 묶음) 탐지가 여기 모인다.
//! Electron 판 `resolve-cli.ts`. ui-hangul-ignore: 개발자 주석

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::process::Command;

use crate::{CliInfo, EngineKind, MissingKind};

/// 자식 환경 전부(부모 환경을 물려받지 않는다)
pub type Env = BTreeMap<String, String>;

pub const EXEC_TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_PATHEXT: &str = ".COM;.EXE;.BAT;.CMD";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exec {
    /// 띄우지 못했거나 신호로 끝났으면 -1
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
    /// 띄우기 실패의 원인
    pub spawn_error: Option<String>,
}

/// Windows 환경 변수 이름은 대소문자를 가리지 않는다(`Path`)
fn env_get<'a>(env: &'a Env, key: &str, windows: bool) -> Option<&'a str> {
    env.get(key).map(String::as_str).or_else(|| {
        windows
            .then(|| {
                env.iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(key))
                    .map(|(_, v)| v.as_str())
            })
            .flatten()
    })
}

fn join(windows: bool, parts: &[&str]) -> String {
    let sep = if windows { "\\" } else { "/" };
    parts
        .iter()
        .map(|p| p.trim_end_matches(['/', '\\']))
        .collect::<Vec<_>>()
        .join(sep)
}

/// CLI 가 든 폴더를 PATH 앞에 붙인 환경 — npm 으로 깔린 CLI(pi·opencode)는 `#!/usr/bin/env node` 라
/// Dock 에서 뜬 앱의 짧은 PATH 로는 런타임을 못 찾는다. nvm·npm 전역 폴더에는 node 가 CLI 옆에 있다
pub fn with_cli_dir(env: &Env, cli: &str) -> Env {
    let mut env = env.clone();
    let Some(dir) = Path::new(cli)
        .parent()
        .map(|d| d.to_string_lossy().into_owned())
        .filter(|d| !d.is_empty())
    else {
        return env;
    };
    let windows = cfg!(windows);
    let key = env
        .keys()
        .find(|k| {
            if windows {
                k.eq_ignore_ascii_case("PATH")
            } else {
                k.as_str() == "PATH"
            }
        })
        .cloned()
        .unwrap_or_else(|| "PATH".to_string());
    let current = env.get(&key).cloned().unwrap_or_default();
    let sep = if windows { ';' } else { ':' };
    let joined = if current.is_empty() {
        dir
    } else {
        format!("{dir}{sep}{current}")
    };
    env.insert(key, joined);
    env
}

/// nvm 이 깐 node 판마다의 전역 bin 에 든 CLI — 새 판이 먼저. pi·opencode 처럼 npm 으로 까는 CLI 만 쓴다
fn node_bin_candidates(env: &Env, name: &str) -> Vec<String> {
    let Some(home) = env_get(env, "HOME", false) else {
        return Vec::new();
    };
    let root = Path::new(home).join(".nvm/versions/node");
    // 폴더 이름은 `v24.21.0` — 글자 순이면 v9 가 v24 뒤에 온다. 숫자로 견준다
    let number = |path: &std::path::PathBuf| -> Vec<u64> {
        path.file_name()
            .and_then(|n| n.to_str())
            .map(|n| {
                n.trim_start_matches('v')
                    .split('.')
                    .map(|p| p.parse().unwrap_or(0))
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut versions: Vec<_> = std::fs::read_dir(&root)
        .map(|it| it.filter_map(Result::ok).map(|e| e.path()).collect())
        .unwrap_or_default();
    versions.sort_by_key(|v| std::cmp::Reverse(number(v)));
    versions
        .into_iter()
        .map(|v| v.join("bin").join(name).to_string_lossy().into_owned())
        .collect()
}

/// 후보 경로를 우선순위대로(존재 여부는 보지 않는다): 설정값 → PATH → 알려진 설치 경로
pub fn cli_candidates(
    name: &str,
    override_path: Option<&str>,
    env: &Env,
    windows: bool,
) -> Vec<String> {
    let names: Vec<String> = if windows {
        env_get(env, "PATHEXT", windows)
            .unwrap_or(DEFAULT_PATHEXT)
            .split(';')
            .filter(|e| !e.is_empty())
            .map(|ext| format!("{name}{}", ext.to_lowercase()))
            .collect()
    } else {
        vec![name.to_string()]
    };
    let home = env_get(env, if windows { "USERPROFILE" } else { "HOME" }, windows);
    let npm_cli = matches!(name, "pi" | "opencode");
    let known: Vec<Option<String>> = if windows {
        vec![
            home.map(|h| join(true, &[h, ".local", "bin", &format!("{name}.exe")])),
            env_get(env, "APPDATA", true).map(|a| join(true, &[a, "npm", &format!("{name}.cmd")])),
            // Codex 공식 설치 스크립트의 Windows 설치 위치 — 설치기가 PATH 를 고쳐도 이미 떠 있는 앱은 옛 PATH 를 쓴다
            (name == "codex")
                .then(|| env_get(env, "LOCALAPPDATA", true))
                .flatten()
                .map(|l| {
                    join(
                        true,
                        &[l, "Programs", "OpenAI", "Codex", "bin", "codex.exe"],
                    )
                }),
        ]
    } else {
        vec![
            // Claude·Codex 공식 설치기가 둘 다 여기 놓는다
            home.map(|h| join(false, &[h, ".local/bin", name])),
            Some(format!("/opt/homebrew/bin/{name}")),
            Some(format!("/usr/local/bin/{name}")),
            // opencode 공식 설치 스크립트·bun·npm 사용자 전역 — npm 으로 까는 CLI(pi·opencode)만
            (name == "opencode")
                .then_some(home)
                .flatten()
                .map(|h| join(false, &[h, ".opencode/bin", name])),
            npm_cli
                .then_some(home)
                .flatten()
                .map(|h| join(false, &[h, ".bun/bin", name])),
            npm_cli
                .then_some(home)
                .flatten()
                .map(|h| join(false, &[h, ".npm-global/bin", name])),
        ]
    };
    let mut out: Vec<String> = Vec::new();
    let mut add = |c: String| {
        if !c.is_empty() && !out.contains(&c) {
            out.push(c);
        }
    };
    if let Some(o) = override_path {
        add(o.to_string());
    }
    let delimiter = if windows { ';' } else { ':' };
    for dir in env_get(env, "PATH", windows)
        .unwrap_or_default()
        .split(delimiter)
    {
        if dir.is_empty() {
            continue;
        }
        for file in &names {
            add(join(windows, &[dir, file]));
        }
    }
    for c in known.into_iter().flatten() {
        add(c);
    }
    out
}

/// 짧은 명령 하나 — 끝날 때까지(상한 `timeout`) 기다리고 출력을 모은다
pub async fn exec(file: &str, args: &[&str], env: &Env, timeout: Duration) -> Exec {
    let mut cmd = Command::new(file);
    cmd.args(args)
        .env_clear()
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(doki_engine::process::CREATE_NO_WINDOW);
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) => {
            return Exec {
                code: -1,
                stdout: String::new(),
                stderr: err.to_string(),
                spawn_error: Some(err.to_string()),
            };
        }
    };
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let collect = async {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let read_out = async {
            if let Some(s) = stdout.as_mut() {
                let _ = s.read_to_end(&mut out).await;
            }
        };
        let read_err = async {
            if let Some(s) = stderr.as_mut() {
                let _ = s.read_to_end(&mut err).await;
            }
        };
        tokio::join!(read_out, read_err);
        let status = child.wait().await;
        (out, err, status)
    };
    match tokio::time::timeout(timeout, collect).await {
        Ok((out, err, status)) => Exec {
            code: status.ok().and_then(|s| s.code()).unwrap_or(-1),
            stdout: String::from_utf8_lossy(&out).into_owned(),
            stderr: String::from_utf8_lossy(&err).into_owned(),
            spawn_error: None,
        },
        // 시간이 넘으면 kill_on_drop 이 자식을 끝낸다
        Err(_) => Exec {
            code: -1,
            stdout: String::new(),
            stderr: format!("{file} did not finish within {timeout:?}"),
            spawn_error: None,
        },
    }
}

enum Probe {
    Version(String),
    SpawnError(String),
    Rejected,
}

/// npm 으로 까는 CLI(pi·opencode)만 제 폴더를 PATH 에 붙여 본다 — Claude·Codex 는 단일 실행 파일이라 그대로 둔다
async fn probe(path: &str, env: &Env, npm_cli: bool) -> Probe {
    let env = if npm_cli {
        with_cli_dir(env, path)
    } else {
        env.clone()
    };
    let run = exec(path, &["--version"], &env, EXEC_TIMEOUT).await;
    if let Some(err) = run.spawn_error {
        return Probe::SpawnError(err);
    }
    if run.code != 0 {
        return Probe::Rejected;
    }
    match run.stdout.trim().lines().next().map(str::trim) {
        Some(v) if !v.is_empty() => Probe::Version(v.to_string()),
        _ => Probe::Rejected,
    }
}

/// 후보를 `<name> --version` 성공으로 검증해 첫 번째를 채택한다 — 못 찾으면 첫 띄우기 실패 사유(없으면 None).
/// `npm_cli`(pi·opencode)면 node 전역 폴더(nvm 등)도 후보로 보고 제 폴더를 PATH 에 붙여 띄운다
async fn find(
    name: &str,
    override_path: Option<&str>,
    env: &Env,
    npm_cli: bool,
) -> Result<(String, String), Option<String>> {
    let mut first_spawn_error: Option<String> = None;
    let mut candidates = cli_candidates(name, override_path, env, cfg!(windows));
    if npm_cli && !cfg!(windows) {
        for c in node_bin_candidates(env, name) {
            if !candidates.contains(&c) {
                candidates.push(c);
            }
        }
    }
    for candidate in candidates {
        if Some(candidate.as_str()) != override_path && !Path::new(&candidate).exists() {
            continue;
        }
        match probe(&candidate, env, npm_cli).await {
            Probe::Version(version) => return Ok((candidate, version)),
            Probe::SpawnError(err) if first_spawn_error.is_none() => {
                first_spawn_error = Some(format!("{candidate}: {err}"));
            }
            _ => {}
        }
    }
    Err(first_spawn_error)
}

/// 엔진이 아닌 프로그램(`node`·`npm`·`python3`)을 엔진 CLI 와 같은 규칙(PATH → 알려진 설치 경로, `--version` 검증)으로 찾는다
pub async fn resolve_program(name: &str, env: &Env) -> Option<String> {
    find(name, None, env, false)
        .await
        .ok()
        .map(|(path, _)| path)
}

/// 각 후보를 `<name> --version` 성공으로 검증해 첫 번째를 채택한다. 설정값은 없어도 시도한다(검증이 판정)
pub async fn resolve_cli(engine: EngineKind, override_path: Option<&str>, env: &Env) -> CliInfo {
    let first_spawn_error =
        match find(engine.name(), override_path, env, engine.lists_models()).await {
            Ok((path, version)) => return CliInfo::Found { path, version },
            Err(err) => err,
        };
    let (kind, detail) = match first_spawn_error {
        Some(detail) => (MissingKind::SpawnFailed, detail),
        None => (MissingKind::NotInstalled, String::new()),
    };
    CliInfo::Missing {
        missing: true,
        kind,
        label: engine.label().to_string(),
        detail,
    }
}
