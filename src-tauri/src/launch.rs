//! 새 창으로 열기 — Tauri 판 AppState 는 보관함 하나라 창마다 보관함을 둘 수 없다. 그래서 실행 파일을 새 프로세스로 다시 띄워
//! `--vault <폴더>` 로 그 보관함을 열게 한다(Electron 판 `openWindow(dir)` 자리). 새 프로세스는 같은 앱 데이터 폴더를 쓴다 —
//! 설정 파일은 임시 파일을 거쳐 바꿔치기로 쓰지만 두 프로세스가 동시에 고치면 나중 쓴 쪽이 이긴다. ui-hangul-ignore: 개발자 주석

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// 새 창 프로세스가 열 보관함을 받는 인자 이름
pub const VAULT_ARG: &str = "--vault";

/// 실행 인자에서 `--vault <폴더>` 의 폴더 — 값이 없거나 비었으면 None(첫 인자는 실행 파일 경로라 건너뛴다)
pub fn vault_arg(args: impl IntoIterator<Item = OsString>) -> Option<PathBuf> {
    let mut args = args.into_iter().skip(1);
    while let Some(arg) = args.next() {
        if arg == VAULT_ARG {
            return args.next().filter(|dir| !dir.is_empty()).map(PathBuf::from);
        }
    }
    None
}

/// 이 앱을 새 프로세스로 띄워 그 보관함을 연다 — 끝나길 기다리지 않는다(끝난 프로세스는 거두기만 한다)
pub fn spawn_window_process(dir: &Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut child = Command::new(exe)
        .arg(VAULT_ARG)
        .arg(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn reads_the_folder_after_the_flag() {
        assert_eq!(
            vault_arg(args(&["doki", "--vault", "/a/b"])),
            Some(PathBuf::from("/a/b"))
        );
    }

    #[test]
    fn no_flag_or_no_value_is_none() {
        assert_eq!(vault_arg(args(&["doki"])), None);
        assert_eq!(vault_arg(args(&["doki", "--vault"])), None);
        assert_eq!(vault_arg(args(&["doki", "--vault", ""])), None);
        // 실행 파일 경로 자리는 인자가 아니다
        assert_eq!(vault_arg(args(&["--vault", "/a"])), None);
    }
}
