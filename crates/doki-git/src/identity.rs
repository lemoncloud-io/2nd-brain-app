//! 앱이 만드는 커밋의 작성자 — GitHub 에 로그인했으면 그 사람의 GitHub 아이디, 아니면 앱 이름(Electron 판 `app-identity.ts`).
//! 문서 기록이 "AI가 씀 · 내가 고침 · 누가 고침" 을 가르는 근거다. 이메일은 GitHub noreply 주소라 공개돼도 된다.
//! 앱 이름을 Doki 로 바꾸는 건 브랜드 슬라이스(s26) — 이미 쓰던 보관함의 기록을 가르는 값이라 함께 옮긴다.
//! ui-hangul-ignore: 개발자 주석

pub const APP_NAME: &str = "2nd-brain";
pub const APP_EMAIL: &str = "vault@2nd-brain.local";
/// 예전 이름으로 남은 앱 커밋 — 이미 쓰던 보관함의 기록을 계속 앱 것으로 가른다
pub const PAST_APP_NAMES: &[&str] = &["eureka-wiki", "2nd-brain Desktop"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubUser {
    pub login: String,
    pub id: u64,
}

pub fn noreply_email(user: &GithubUser) -> String {
    format!("{}+{}@users.noreply.github.com", user.id, user.login)
}

/// 커밋 앞에 붙이는 `-c user.name=… -c user.email=…` — 사용자 전역 git 설정보다 앞선다
pub fn identity_args(user: Option<&GithubUser>) -> Vec<String> {
    let (name, email) = match user {
        Some(user) => (user.login.clone(), noreply_email(user)),
        None => (APP_NAME.to_string(), APP_EMAIL.to_string()),
    };
    vec![
        "-c".into(),
        format!("user.name={name}"),
        "-c".into(),
        format!("user.email={email}"),
    ]
}
