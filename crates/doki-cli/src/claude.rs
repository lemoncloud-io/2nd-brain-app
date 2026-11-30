//! Claude CLI 로그인 상태·로그인·로그아웃(Electron 판 `claude-cli.ts`). ui-hangul-ignore: 개발자 주석

use std::process::Stdio;

use serde_json::Value;

use crate::AuthState;
use crate::resolve::{EXEC_TIMEOUT, Env, exec};

/// `claude auth status` — 못 돌렸거나 못 읽었으면 Err(원문). 부르는 쪽은 그걸 "모름" 으로 둔다
pub async fn claude_auth_status(cli: &str, env: &Env) -> Result<AuthState, String> {
    let run = exec(cli, &["auth", "status"], env, EXEC_TIMEOUT).await;
    if run.code != 0 {
        return Err(format!("claude auth status failed (exit {})", run.code));
    }
    let parsed: Value = serde_json::from_str(run.stdout.trim())
        .map_err(|_| "could not parse claude auth status output".to_string())?;
    if !parsed.is_object() {
        return Err("could not parse claude auth status output".into());
    }
    let text = |k: &str| parsed.get(k).and_then(Value::as_str).map(str::to_string);
    Ok(AuthState {
        logged_in: parsed.get("loggedIn") == Some(&Value::Bool(true)),
        email: text("email"),
        auth_method: text("authMethod"),
        unknown: false,
    })
}

/// 브라우저 로그인 흐름을 띄우고 기다리지 않는다 — 끝났는지는 화면이 상태를 다시 물어 안다
pub fn launch_login(cli: &str, args: &[&str], env: &Env) -> std::io::Result<()> {
    let mut cmd = std::process::Command::new(cli);
    cmd.args(args)
        .env_clear()
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // 앱과 다른 그룹 — 앱이 꺼져도 로그인 창은 남는다
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(
        &mut cmd,
        doki_engine::process::CREATE_NO_WINDOW,
    );
    let mut child = cmd.spawn()?;
    // 끝난 자식을 거둔다(좀비를 남기지 않게)
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// TTY 없이 띄워도 브라우저 흐름이 뜬다(옛 판 실측 2.1.270)
pub fn start_claude_login(cli: &str, env: &Env) -> std::io::Result<()> {
    launch_login(cli, &["auth", "login"], env)
}

/// 끝날 때까지 기다린다 — 끊긴 뒤의 상태를 그 자리에서 보여 줘야 한다. 실패는 원문을 들고 Err
pub async fn logout_claude(cli: &str, env: &Env) -> Result<(), String> {
    let run = exec(cli, &["auth", "logout"], env, EXEC_TIMEOUT).await;
    if run.code == 0 {
        return Ok(());
    }
    let stderr = run.stderr.trim();
    Err(if stderr.is_empty() {
        format!("claude auth logout failed (exit {})", run.code)
    } else {
        stderr.to_string()
    })
}
