//! OS 에 열기를 넘기는 길 — 바깥 주소·보관함 파일·Finder 에서 보기(Electron 판 shell.openExternal·openPath·showItemInFolder).
//! 어떤 주소·경로를 열지는 명령이 가려서 부르고, 여기는 가린 뒤의 실제 열기와 주소 판정만 둔다. ui-hangul-ignore: 주석

use std::path::{Path, PathBuf};
use std::process::Command;

/// 열어 달라는 요청 — 앱은 OS 로, 테스트는 기록으로 받는다
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenRequest {
    /// 주소 — 기본 브라우저·메일 앱·(obsidian:// 은 명령이 직접)
    Url(String),
    /// 파일·폴더 — 기본 앱으로
    Path(PathBuf),
    /// 파일 관리자에서 그 항목을 고른 채로
    Reveal(PathBuf),
}

/// 렌더러가 넘긴 주소를 OS 에 넘겨도 되나 — http·https·mailto 만(그 밖은 앱·파일을 띄우는 길이다)
pub fn is_openable_url(raw: &str) -> bool {
    openable_url(raw).is_some()
}

/// 넘겨도 되는 주소면 원문 그대로 — 파서는 앞뒤 공백·제어 글자를 접어 통과시키지만 OS 는 원문을 받으므로
/// 그런 주소는 거절한다(" https://…" 가 파일 경로로 읽힐 수 있다)
pub fn openable_url(raw: &str) -> Option<String> {
    if raw.trim() != raw || raw.chars().any(char::is_control) {
        return None;
    }
    tauri::Url::parse(raw)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https" | "mailto"))
        .map(|_| raw.to_string())
}

/// Windows 에 그 주소 스킴을 여는 앱이 등록돼 있나 — explorer 는 못 열어도 성공으로 끝나서 미리 본다
/// (Obsidian 이 없으면 폴더로 넘어가야 한다)
fn has_url_handler(url: &str) -> bool {
    let Some((scheme, _)) = url.split_once(':') else {
        return false;
    };
    if matches!(scheme, "http" | "https" | "mailto") {
        return true;
    }
    Command::new("reg")
        .args(["query", &format!("HKCR\\{scheme}"), "/v", "URL Protocol"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn run(program: &str, args: &[&std::ffi::OsStr]) -> Result<(), String> {
    match Command::new(program).args(args).status() {
        // explorer 는 열어도 1 로 끝날 때가 있다
        Ok(status) if status.success() || program == "explorer" => Ok(()),
        Ok(status) => Err(format!("{program} exited with {status}")),
        Err(err) => Err(format!("{program}: {err}")),
    }
}

/// 실제 열기 — 앱 기본값
pub fn open_in_os(req: &OpenRequest) -> Result<(), String> {
    use std::ffi::OsStr;
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    match req {
        OpenRequest::Url(url) => {
            if cfg!(windows) && !has_url_handler(url) {
                return Err(format!("no app is registered for {url}"));
            }
            run(opener, &[OsStr::new(url)])
        }
        OpenRequest::Path(path) => run(opener, &[path.as_os_str()]),
        OpenRequest::Reveal(path) => {
            if cfg!(target_os = "macos") {
                run("open", &[OsStr::new("-R"), path.as_os_str()])
            } else if cfg!(windows) {
                let mut select = std::ffi::OsString::from("/select,");
                select.push(path);
                run("explorer", &[&select])
            } else {
                // 파일 관리자가 항목을 고르는 표준 길이 없다 — 들어 있는 폴더를 연다
                run(opener, &[parent_or_self(path).as_os_str()])
            }
        }
    }
}

fn parent_or_self(path: &Path) -> &Path {
    path.parent().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_and_mail_addresses_are_openable() {
        for ok in [
            "https://a.b/c?d=1#e",
            "http://localhost:3000",
            "mailto:x@y.z",
        ] {
            assert!(is_openable_url(ok), "{ok}");
        }
        for bad in [
            "",
            "   ",
            "a.b",
            "javascript:alert(1)",
            "file:///etc/hosts",
            "obsidian://open?path=%2Fx",
            "data:text/plain,hi",
            "vault://x",
            " https://a.b",
            "https://a.b\n",
            "https://a\tb.c",
            "HTTPS://A.B",
        ] {
            // 대문자 스킴은 파서가 소문자로 접으니 통과한다 — 나머지는 거절
            assert_eq!(is_openable_url(bad), bad == "HTTPS://A.B", "{bad:?}");
        }
    }
}
