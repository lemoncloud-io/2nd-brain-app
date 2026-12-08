//! 선언된 도구를 자식 프로세스로 띄우고 포트가 열리길 기다린다. 자식은 unix 에서 프로세스 그룹 우두머리,
//! Windows 에서 창 없는 새 프로세스 그룹이라 끌 때 `doki_engine::process::kill_tree` 로 손주(npm → node)까지 끝난다.
//! 출력은 기록 파일 하나로 — 실패하면 끝줄을 "자세히" 에 싣는다.
//! ui-hangul-ignore: 개발자 주석

use std::collections::BTreeMap;
use std::fs::File;
use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const PROBE_TIMEOUT: Duration = Duration::from_millis(400);
const POLL: Duration = Duration::from_millis(150);

/// 프로그램(찾은 전체 경로)을 cwd 에서 띄운다 — 환경은 넘긴 것만(부모 환경을 물려받지 않는다)
pub fn spawn(
    program: &str,
    args: &[String],
    cwd: &Path,
    env: &BTreeMap<String, String>,
    log: &Path,
) -> io::Result<Child> {
    if let Some(dir) = log.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let out = File::create(log)?;
    let err = out.try_clone()?;
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .env_clear()
        .envs(env)
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(doki_engine::process::CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    }
    cmd.spawn()
}

/// 이 기기의 그 포트가 연결을 받는가 — IPv4 먼저, 안 되면 IPv6 루프백
pub async fn port_open(port: u16) -> bool {
    for ip in [
        SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        SocketAddr::from((Ipv6Addr::LOCALHOST, port)),
    ] {
        if let Ok(Ok(_)) =
            tokio::time::timeout(PROBE_TIMEOUT, tokio::net::TcpStream::connect(ip)).await
        {
            return true;
        }
    }
    false
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wait {
    Ready,
    /// 포트가 열리기 전에 끝났다 — 끝 코드(신호로 끝났으면 None)
    Exited(Option<i32>),
    /// 기다리는 사이 앱이 자식을 거뒀다(종료 정리)
    Stopped,
    Timeout,
}

/// 기다리는 동안 자식의 상태 — 자식은 부르는 쪽이 쥐고 있다(앱 종료가 기다리는 자식도 끌 수 있게)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildState {
    Running,
    Exited(Option<i32>),
    /// 이미 거둬 갔다
    Gone,
}

/// 포트가 열리거나, 자식이 끝나거나, 상한을 넘을 때까지 — `state` 가 자식 상태를 알려 준다
pub async fn wait_port(port: u16, limit: Duration, mut state: impl FnMut() -> ChildState) -> Wait {
    let start = Instant::now();
    loop {
        if port_open(port).await {
            return Wait::Ready;
        }
        match state() {
            ChildState::Running => {}
            ChildState::Exited(code) => return Wait::Exited(code),
            ChildState::Gone => return Wait::Stopped,
        }
        if start.elapsed() >= limit {
            return Wait::Timeout;
        }
        tokio::time::sleep(POLL).await;
    }
}

/// 기록 파일 끝 몇 줄 — 실패 "자세히" 용
pub fn log_tail(log: &Path, lines: usize) -> String {
    let text = std::fs::read(log)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}
