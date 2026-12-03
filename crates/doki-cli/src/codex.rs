//! Codex CLI 로그인 상태·로그인·로그아웃(Electron 판 `codex-cli.ts`). ui-hangul-ignore: 개발자 주석

use crate::AuthState;
use crate::claude::launch_login;
use crate::resolve::{EXEC_TIMEOUT, Env, exec};

/// 옛 판 실측(0.154.0, 로그인): stdout 은 비고 stderr 에 "Logged in using ChatGPT", exit 0.
/// `login status` 자체가 없는 판이면 미로그인이 아니라 "모른다" 다 — Err
pub async fn codex_auth_status(cli: &str, env: &Env) -> Result<AuthState, String> {
    let run = exec(cli, &["login", "status"], env, EXEC_TIMEOUT).await;
    let output = format!("{}\n{}", run.stdout, run.stderr);
    if let Some(method) = output
        .lines()
        .find_map(|l| l.strip_prefix("Logged in using "))
        .map(str::trim)
        .filter(|m| !m.is_empty())
    {
        return Ok(AuthState {
            logged_in: true,
            auth_method: Some(method.to_string()),
            ..AuthState::default()
        });
    }
    let lower = output.to_lowercase();
    let not_understood = [
        "unrecognized",
        "unexpected argument",
        "unknown command",
        "unknown subcommand",
        "usage",
    ]
    .iter()
    .any(|w| lower.contains(w));
    if run.code != 0 && not_understood {
        return Err(format!(
            "could not understand codex login status (exit {})",
            run.code
        ));
    }
    Ok(AuthState::default())
}

/// ChatGPT 로그인 브라우저 흐름을 연다 — 끝났는지는 화면이 상태를 다시 물어 안다
pub fn start_codex_login(cli: &str, env: &Env) -> std::io::Result<()> {
    launch_login(cli, &["login"], env)
}

pub async fn logout_codex(cli: &str, env: &Env) -> Result<(), String> {
    let run = exec(cli, &["logout"], env, EXEC_TIMEOUT).await;
    if run.code == 0 {
        return Ok(());
    }
    let stderr = run.stderr.trim();
    Err(if stderr.is_empty() {
        format!("codex logout failed (exit {})", run.code)
    } else {
        stderr.to_string()
    })
}
