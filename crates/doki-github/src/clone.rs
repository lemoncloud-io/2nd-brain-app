//! 팀 보관함에 들어가기 — 주소 하나로 받아 바로 열 수 있는 폴더를 만든다(Electron 판 `vault/clone-service.ts`).
//! 받는 일은 오래 걸리고 GitHub 로그인 토큰을 실어야 해서 `doki-git` 의 `spawn` 창구를 탄다.
//! 실패는 종류로 돌려주고 문장은 렌더러 사전 `syncMain.clone*` 이 만든다.
//! ui-hangul-ignore: 개발자 주석

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use doki_git::{
    FailureCause, Git, GitFailure, GitFailureKind, SpawnOpts, failure_kind, last_stderr_line,
};
use doki_vault::{REQUIRED_ENTRIES, VaultKind, open_vault};
use regex::Regex;
use serde::Serialize;

/// 받기 시간 제한 — 오래 걸려 멈추면 다시 받게 한다
const CLONE_TIMEOUT: Duration = Duration::from_secs(60);

static FOLDER_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9._-]+$").expect("folder name pattern"));

/// 받지 못한 이유 — 문장은 렌더러 사전 `syncMain.clone*`·`githubMain.signedOut`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum CloneFailure {
    /// 폴더 이름으로 쓸 수 없는 주소
    BadUrl,
    /// 같은 이름 폴더가 이미 있고 비어 있지 않다
    Exists {
        name: String,
    },
    Timeout,
    /// git 을 띄우지 못했다 — 원문
    Spawn {
        detail: String,
    },
    /// 로그인하지 않아 띄우지 않았다
    Login,
    /// 로그인이 있는데 거절됐다
    Auth,
    /// 저장소가 안 보인다 — 방금 만든 저장소면 잠시 뒤 다시 받을 만하다
    NotFound,
    Offline,
    /// 그 밖 — git 이 한 마지막 말(앞에 ` — ` 가 붙어 있다)
    Failed {
        detail: String,
    },
    /// 커밋이 아직 없다 — 템플릿으로 막 만든 저장소는 내용이 늦게 찬다
    Empty,
    /// 받았지만 보관함이 아니다. `missing` 이 비면 읽기 중심 폴더라서다
    NotVault {
        missing: Vec<String>,
    },
}

/// 주소 끝의 저장소 이름 — 받은 것을 담을 폴더 이름이 된다. 폴더 이름으로 쓸 수 없으면 None:
/// `.`·`..` 를 그대로 쓰면 고른 폴더나 그 부모를 가리키고, 실패 정리가 남의 폴더를 지운다
pub fn repo_folder_name(url: &str) -> Option<String> {
    let trimmed = url.trim_end_matches(['/', '\\']);
    let last = trimmed
        .split(['/', '\\', ':'])
        .rfind(|part| !part.is_empty())
        .unwrap_or_default();
    let name = last.strip_suffix(".git").unwrap_or(last);
    (!name.is_empty() && name != "." && name != ".." && FOLDER_NAME.is_match(name))
        .then(|| name.to_string())
}

/// git clone 실패 → 종류
pub fn clone_failure(run: &GitFailure) -> CloneFailure {
    match run.failure {
        FailureCause::Timeout => return CloneFailure::Timeout,
        FailureCause::Spawn => {
            return CloneFailure::Spawn {
                detail: run.stderr.clone(),
            };
        }
        FailureCause::Exit | FailureCause::Login => {}
    }
    match failure_kind(run) {
        GitFailureKind::Login => CloneFailure::Login,
        GitFailureKind::Auth => CloneFailure::Auth,
        GitFailureKind::NotFound => CloneFailure::NotFound,
        GitFailureKind::Offline => CloneFailure::Offline,
        GitFailureKind::Rejected | GitFailureKind::Unknown => CloneFailure::Failed {
            detail: last_stderr_line(&run.stderr),
        },
    }
}

/// 받은 것을 치운다 — 미리 있던 빈 폴더는 폴더째 지우지 않고 비우기만 한다
fn clear_out(dir: &Path, keep_dir: bool) {
    // 치우기가 실패해도(Windows 파일 잠금 등) 받기 실패의 원래 사유를 돌려준다 — 다음 시도가 "이미 있다" 로 말한다
    let result = (|| -> std::io::Result<()> {
        if !dir.exists() {
            return Ok(());
        }
        if !keep_dir {
            return fs::remove_dir_all(dir);
        }
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir() {
                fs::remove_dir_all(&path)?;
            } else {
                fs::remove_file(&path)?;
            }
        }
        Ok(())
    })();
    if let Err(err) = result {
        eprintln!(
            "could not clean up the partial clone {}: {err}",
            dir.display()
        );
    }
}

fn is_empty_dir(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_none())
}

/// `parent` 안에 저장소 이름 폴더를 만들어 받는다. 받은 것이 보관함이 아니면 그 폴더를 비우고 거절한다 —
/// 반쯤 받은 폴더를 남기면 다음 시도가 "이미 있다" 로 막힌다
pub fn clone_vault(git: &Git, url: &str, parent: &Path) -> Result<PathBuf, CloneFailure> {
    let name = repo_folder_name(url).ok_or(CloneFailure::BadUrl)?;
    clone_named(git, url, parent, &name)
}

/// 정해 둔 폴더(없거나 빈 폴더)로 받는다 — 첫 실행처럼 앱이 폴더 이름을 정할 때. 대소문자를 가리지 않는 디스크에서
/// 저장소 이름(`doki`) 폴더가 기존 `Doki` 와 겹치지 않게 부르는 쪽이 `new_vault_dir` 로 고른다
pub fn clone_vault_into(git: &Git, url: &str, dir: &Path) -> Result<PathBuf, CloneFailure> {
    let (Some(parent), Some(name)) = (dir.parent(), dir.file_name().and_then(|n| n.to_str()))
    else {
        return Err(CloneFailure::BadUrl);
    };
    clone_named(git, url, parent, name)
}

fn clone_named(git: &Git, url: &str, parent: &Path, name: &str) -> Result<PathBuf, CloneFailure> {
    let dir = parent.join(name);
    let existed = dir.exists();
    if existed && !is_empty_dir(&dir) {
        return Err(CloneFailure::Exists { name: name.into() });
    }
    let opts = SpawnOpts {
        timeout: CLONE_TIMEOUT,
        ..SpawnOpts::default()
    };
    if let Err(run) = git.spawn(parent, &["clone", "--", url, name], &opts) {
        clear_out(&dir, existed);
        return Err(clone_failure(&run));
    }
    // 커밋이 없는 저장소는 clone 이 성공으로 끝난다
    let only_git = fs::read_dir(&dir)
        .is_ok_and(|entries| entries.flatten().all(|entry| entry.file_name() == ".git"));
    if only_git {
        clear_out(&dir, existed);
        return Err(CloneFailure::Empty);
    }
    let opened = open_vault(&dir);
    if opened != Ok(VaultKind::Full) {
        // 읽기 중심(generic)으로 열려도 무엇이 빠졌는지 이름으로 말한다 — 치우기 전에 센다
        let missing = match opened {
            Err(missing) => missing,
            Ok(_) => REQUIRED_ENTRIES
                .iter()
                .filter(|entry| !dir.join(entry).exists())
                .map(|entry| (*entry).to_string())
                .collect(),
        };
        clear_out(&dir, existed);
        return Err(CloneFailure::NotVault { missing });
    }
    Ok(dir)
}
