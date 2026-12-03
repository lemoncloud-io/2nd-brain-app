//! 환경 변수로 거는 git 설정 — 파일(.git/config)에도 argv 에도 남지 않는다(Electron 판 `withGitConfig`·`withPlainPaths`·`gitAuthEnv`).
//! ui-hangul-ignore: 개발자 주석

use std::collections::BTreeMap;
use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

pub type Env = BTreeMap<String, String>;

/// 환경 변수 설정 하나를 이미 있는 `GIT_CONFIG_COUNT` 뒤에 덧붙인다(git 2.31+ 가 명령줄 `-c` 와 같은 자리로 읽는다)
pub fn with_git_config(env: &mut Env, key: &str, value: &str) {
    let count: usize = env
        .get("GIT_CONFIG_COUNT")
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or(0);
    env.insert("GIT_CONFIG_COUNT".into(), (count + 1).to_string());
    env.insert(format!("GIT_CONFIG_KEY_{count}"), key.into());
    env.insert(format!("GIT_CONFIG_VALUE_{count}"), value.into());
}

/// `core.quotePath=false` — 기본값이면 git 이 한글 경로를 `"\354\225\210…"` 처럼 감싸 `-z` 없이 읽는 호출이 실제 이름과 어긋난다
pub fn with_plain_paths(env: &mut Env) {
    with_git_config(env, "core.quotePath", "false");
}

/// 보관함 로컬 설정의 코드 실행을 끊는다 — `core.fsmonitor` 훅(status 계열)과 `.git/hooks`(commit 계열).
/// 보관함은 남의 폴더일 수 있다(입양·USB 이동). 환경 설정은 저장소 `.git/config` 를 이긴다
pub fn without_repo_exec(env: &mut Env, empty_hooks_dir: &Path) {
    with_git_config(env, "core.fsmonitor", "false");
    with_git_config(env, "core.hooksPath", &empty_hooks_dir.to_string_lossy());
}

/// extraHeader 가 실리는 주소 접두 — [`crate::is_github_https`] 와 같은 판정이어야 한다
pub const GITHUB_HEADER_KEY: &str = "http.https://github.com/.extraHeader";

/// GitHub 로그인 토큰을 github.com 으로 가는 요청에만 붙인다 — `http.<url>.extraHeader` 는 그 주소로 시작하는 요청에만 실린다
pub fn with_github_auth(env: &mut Env, token: &str) {
    let basic = STANDARD.encode(format!("x-access-token:{token}"));
    with_git_config(
        env,
        GITHUB_HEADER_KEY,
        &format!("AUTHORIZATION: basic {basic}"),
    );
    env.insert("GIT_TERMINAL_PROMPT".into(), "0".into());
}
