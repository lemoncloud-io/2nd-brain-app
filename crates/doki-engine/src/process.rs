//! 자식 프로세스 묶음 끝내기·살아 있는지 보기 — 원샷 실행과 켜 둔 세션이 같이 쓴다.
//! unix 는 자식을 프로세스 그룹 우두머리로 띄우고 그룹째, Windows 는 `taskkill /T` 로 자식 트리째 끝낸다.
//! ui-hangul-ignore: 개발자 주석

/// 그룹(Windows 는 트리)째 강제로 끝낸다 — 이미 끝났으면 아무 일도 없다
#[cfg(unix)]
pub fn kill_tree(pid: Option<u32>) {
    signal_group(pid, nix::sys::signal::Signal::SIGKILL);
}

/// 그룹째 끝내 달라고 한다(unix SIGTERM — 무시하는 프로그램은 [`kill_tree`] 로). Windows 는 언제나 강제 종료다
#[cfg(unix)]
pub fn terminate_tree(pid: Option<u32>) {
    signal_group(pid, nix::sys::signal::Signal::SIGTERM);
}

#[cfg(unix)]
fn signal_group(pid: Option<u32>, signal: nix::sys::signal::Signal) {
    use nix::sys::signal::killpg;
    use nix::unistd::Pid;
    let Some(pid) = pid.and_then(|p| i32::try_from(p).ok()) else {
        return;
    };
    // 이미 다 끝난 그룹이면 ESRCH — 할 일이 없다
    let _ = killpg(Pid::from_raw(pid), signal);
}

#[cfg(not(unix))]
pub fn terminate_tree(pid: Option<u32>) {
    kill_tree(pid);
}

#[cfg(windows)]
pub fn kill_tree(pid: Option<u32>) {
    use std::os::windows::process::CommandExt;
    let Some(pid) = pid else {
        return;
    };
    // .cmd 묶음이 띄운 node 까지 — 새 콘솔 창은 띄우지 않는다
    let _ = std::process::Command::new("taskkill")
        .args(["/pid", &pid.to_string(), "/T", "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

#[cfg(not(any(unix, windows)))]
pub fn kill_tree(_pid: Option<u32>) {}

#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 그 pid 의 프로세스가 살아 있나 — 다른 사용자의 살아 있는 프로세스(EPERM)도 산 것으로 본다
#[cfg(unix)]
pub fn is_alive(pid: u32) -> bool {
    use nix::errno::Errno;
    use nix::sys::signal::kill;
    use nix::unistd::Pid;
    let Ok(raw) = i32::try_from(pid) else {
        return false;
    };
    matches!(kill(Pid::from_raw(raw), None), Ok(()) | Err(Errno::EPERM))
}

#[cfg(windows)]
pub fn is_alive(pid: u32) -> bool {
    use std::os::windows::process::CommandExt;
    // 표준 라이브러리에 pid 로 여는 길이 없다 — tasklist 가 그 pid 줄을 내면 산 것이다
    std::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\"")))
}

#[cfg(not(any(unix, windows)))]
pub fn is_alive(_pid: u32) -> bool {
    true
}
