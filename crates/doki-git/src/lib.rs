//! 앱에 번들한 git(dugite-native) 실행 — 사용자 PC 의 git 에 기대지 않는다. 볼트 git 은 [`Git`] 한 곳에서만 띄운다.
//! 번들이 없으면 시스템 git 으로 떨어지지 않고 `GitError::BundleMissing` 으로 끝난다.
//! 환경 구성은 dugite `setupEnvironment`(node_modules/dugite/build/lib/git-environment.js)와 같다.
//! ui-hangul-ignore: 개발자 주석

mod config;
mod failure;
mod git;
mod identity;

pub use config::{
    Env, GITHUB_HEADER_KEY, with_git_config, with_github_auth, with_plain_paths, without_repo_exec,
};
pub use failure::{GitFailureKind, classify_git_failure, failure_kind, last_stderr_line};
pub use git::{
    FailureCause, GIT_TIMEOUT, Git, GitFailure, GitOutput, OUTPUT_CAP, SpawnOpts, TokenSource,
    is_github_https,
};
pub use identity::{
    APP_EMAIL, APP_NAME, GithubUser, PAST_APP_EMAILS, PAST_APP_NAMES, identity_args, is_app_author,
    noreply_email,
};

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("bundled git not found at {0}")]
    BundleMissing(PathBuf),
    #[error("failed to spawn git: {0}")]
    Spawn(#[from] std::io::Error),
    #[error("git exited with {code:?}: {stderr}")]
    Failed { code: Option<i32>, stderr: String },
    /// 네트워크 명령은 시간 제한·로그인 확인이 있는 `Git::spawn` 으로만 띄운다
    #[error("network git must go through Git::spawn: {0}")]
    NetworkNeedsSpawn(String),
}

/// 번들 git 한 벌 — `root` 는 dugite-native 아카이브를 푼 폴더(`resources/git/<target>`)
#[derive(Debug, Clone)]
pub struct GitRuntime {
    root: PathBuf,
}

/// 이 빌드가 싣는 번들 타깃 이름 — `scripts/fetch-git.mjs` 의 TARGETS 키와 같다
pub const fn host_target() -> &'static str {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "darwin-arm64"
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        "win32-x64"
    } else {
        "unsupported"
    }
}

fn binary_in(root: &Path) -> PathBuf {
    if cfg!(windows) {
        root.join("cmd").join("git.exe")
    } else {
        root.join("bin").join("git")
    }
}

impl GitRuntime {
    /// 번들 폴더에 git 실행 파일이 있을 때만 만든다
    pub fn from_root(root: impl Into<PathBuf>) -> Result<Self, GitError> {
        let root = root.into();
        let binary = binary_in(&root);
        if !binary.is_file() {
            return Err(GitError::BundleMissing(binary));
        }
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn binary(&self) -> PathBuf {
        binary_in(&self.root)
    }

    /// 번들 git 을 돌릴 환경 — `base` 위에 dugite 와 같은 변수를 얹는다.
    /// PATH 앞에 번들 bin 을 둬 CLI 엔진이 띄우는 에이전트의 `git` 도 번들을 쓰게 한다(Electron 판 `gitRuntime`).
    pub fn env(&self, base: &[(String, String)]) -> Result<BTreeMap<String, String>, GitError> {
        let mut env: BTreeMap<String, String> = BTreeMap::new();
        for (key, value) in base {
            // Windows 환경 변수 이름은 대소문자를 가리지 않는다(`Path`·`PATH`) — dugite EnvMap 처럼 한 키로 합친다
            let key = if cfg!(windows) && key.eq_ignore_ascii_case("PATH") {
                "PATH".to_string()
            } else {
                key.clone()
            };
            env.insert(key, value.clone());
        }
        let root = &self.root;
        let (prepend, exec_path) = if cfg!(windows) {
            let mingw = root.join("mingw64");
            (
                // dugite 와 같은 두 자리(mingw64\\bin;mingw64\\usr\\bin)
                vec![mingw.join("bin"), mingw.join("usr").join("bin")],
                mingw.join("libexec").join("git-core"),
            )
        } else {
            (
                vec![root.join("bin")],
                root.join("libexec").join("git-core"),
            )
        };
        let mut paths: Vec<PathBuf> = prepend;
        if let Some(old) = env.get("PATH") {
            paths.extend(std::env::split_paths(&OsString::from(old)));
        }
        let joined = std::env::join_paths(paths).map_err(|e| {
            GitError::Spawn(std::io::Error::new(std::io::ErrorKind::InvalidInput, e))
        })?;
        env.insert("PATH".into(), joined.to_string_lossy().into_owned());
        env.insert(
            "GIT_EXEC_PATH".into(),
            exec_path.to_string_lossy().into_owned(),
        );
        if !cfg!(windows) {
            env.entry("GIT_CONFIG_SYSTEM".into()).or_insert_with(|| {
                root.join("etc")
                    .join("gitconfig")
                    .to_string_lossy()
                    .into_owned()
            });
            env.insert(
                "GIT_TEMPLATE_DIR".into(),
                root.join("share")
                    .join("git-core")
                    .join("templates")
                    .to_string_lossy()
                    .into_owned(),
            );
        }
        Ok(env)
    }

    /// 번들 git 명령 — 환경은 `base` 만에서 출발한다(부모 프로세스 환경을 물려받지 않는다)
    pub fn command(&self, args: &[&str], base: &[(String, String)]) -> Result<Command, GitError> {
        let mut cmd = Command::new(self.binary());
        cmd.args(args).env_clear().envs(self.env(base)?);
        Ok(cmd)
    }

    pub fn version(&self, base: &[(String, String)]) -> Result<String, GitError> {
        let out = self.command(&["--version"], base)?.output()?;
        if !out.status.success() {
            return Err(GitError::Failed {
                code: out.status.code(),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            });
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }
}
