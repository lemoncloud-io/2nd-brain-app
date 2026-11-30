//! 내 수정을 팀 확인 요청으로 — 기본 줄기에 쌓인 안 올린 작업을 작업 이름 하나로 올리고 PR 을 연다(Electron 판 `review/edit-share.ts`).
//! 열어 둔 요청이 아직 열려 있으면 새로 열지 않고 같은 이름으로 다시 올려 거기에 더한다. 머지는 사람이 웹에서 한다.
//! 연 요청은 보관함 안(.git 아래, 커밋되지 않는 곳)에 기억한다 — 파일 이름은 Electron 판과 같아 같은 보관함을 둘 다 읽는다.
//! 공개 저장소면 올리기 전에 막는다.
//! ui-hangul-ignore: 개발자 주석

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use doki_git::Git;
use serde::{Deserialize, Serialize};

use crate::pulls::{GithubFailure, NewPullRequest, PullRequest};
use crate::remote::{PushFailure, REMOTE, read_remote};

/// 열어 둔 요청 — `branch` 는 팀 저장소 쪽 이름이다(이 보관함에는 그 이름의 브랜치가 없다)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditShare {
    pub branch: String,
    pub number: u64,
    pub url: String,
}

/// 화면에 보일 요청 상태 — `unsent` = 요청에 아직 안 실린 새 작업 수
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
pub struct SharedReview {
    pub url: String,
    pub unsent: u32,
}

/// 보내지 못한 이유 — 문장은 렌더러 사전
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ShareFailure {
    NotLinked,
    PublicRepo,
    NoDefaultBranch,
    /// 실어 갈 위키화 요청이 아직 열려 있는지 모른다
    DraftPrUnknown,
    /// 열어 둔 수정 요청이 아직 열려 있는지 모른다
    EditPrUnknown,
    Push {
        reason: PushFailure,
    },
    Github {
        reason: GithubFailure,
    },
}

/// 바깥 일 — 공개 여부·올리기·PR. 시험이 갈아 끼운다
pub trait ShareDeps {
    /// 팀 저장소가 로그인 없이 보이는가 — 모르면 None(막지 않는다)
    fn is_public(&self, web_url: &str) -> Option<bool>;
    fn push(&self, local: &str, remote: &str) -> Result<(), PushFailure>;
    fn open_pull_request(&self, input: &NewPullRequest<'_>) -> Result<PullRequest, GithubFailure>;
    /// 그 요청이 아직 열려 있나 — 물어보지 못했으면 None
    fn is_open(&self, url: &str, number: u64) -> Option<bool>;
    /// 작업 이름에 붙일 이 컴퓨터의 시각 — `2026-09-24-1405`
    fn stamp(&self) -> String;
}

/// 실제 바깥 일 — 공개 여부는 기억(`Visibility`)을 거쳐 묻고, 올리기는 보관함 git, PR 은 로그인 토큰으로
pub struct LiveShareDeps<'a> {
    pub git: &'a Git,
    pub vault: &'a Path,
    pub endpoints: &'a crate::Endpoints,
    pub token: Option<String>,
    pub visibility: &'a crate::Visibility,
}

impl ShareDeps for LiveShareDeps<'_> {
    fn is_public(&self, web_url: &str) -> Option<bool> {
        self.visibility.check(web_url)
    }

    fn push(&self, local: &str, remote: &str) -> Result<(), PushFailure> {
        crate::remote::push_branch_as(self.git, self.vault, local, remote)
    }

    fn open_pull_request(&self, input: &NewPullRequest<'_>) -> Result<PullRequest, GithubFailure> {
        crate::pulls::create_pull_request(self.endpoints, self.token.as_deref(), input)
    }

    fn is_open(&self, url: &str, number: u64) -> Option<bool> {
        crate::pulls::pull_request_open(self.endpoints, self.token.as_deref(), url, number)
    }

    fn stamp(&self) -> String {
        jiff::Zoned::now().strftime("%Y-%m-%d-%H%M").to_string()
    }
}

/// .git 안 상태 파일 이름은 2nd-brain 때 것 그대로 — 바꾸면 이미 쓰던 보관함의 공유 중 수정·팀 요청 기록을 잃는다
fn store(vault: &Path) -> PathBuf {
    vault.join(".git").join("2nd-brain-edit-share.json")
}

fn team_reviews_file(vault: &Path) -> PathBuf {
    vault.join(".git").join("2nd-brain-team-reviews.json")
}

pub fn read_edit_share(vault: &Path) -> Option<EditShare> {
    serde_json::from_slice(&fs::read(store(vault)).ok()?).ok()
}

fn forget(vault: &Path) {
    let _ = fs::remove_file(store(vault));
}

fn remember(vault: &Path, share: &EditShare) -> std::io::Result<()> {
    let path = store(vault);
    let tmp = path.with_extension("json.tmp");
    fs::write(
        &tmp,
        serde_json::to_vec_pretty(share).map_err(std::io::Error::other)?,
    )?;
    fs::rename(&tmp, &path)
}

#[derive(Deserialize)]
struct TeamReview {
    number: u64,
    url: String,
}

/// 승인한 위키화를 팀에 보낸 요청 — 승인 보내기(s14 뒤)가 쓴다. 읽기만 한다
fn team_reviews(vault: &Path) -> BTreeMap<String, TeamReview> {
    fs::read(team_reviews_file(vault))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn answers(git: &Git, vault: &Path, args: &[&str]) -> bool {
    git.run(vault, args).is_ok()
}

fn has_ref(git: &Git, vault: &Path, reference: &str) -> bool {
    answers(git, vault, &["rev-parse", "--verify", "--quiet", reference])
}

fn is_ancestor(git: &Git, vault: &Path, reference: &str, of: &str) -> bool {
    answers(git, vault, &["merge-base", "--is-ancestor", reference, of])
}

/// 올려 둔 요청이 아직 팀 확인을 기다리나 — 그 이름이 기본 줄기에 들어 있고 팀 최신에는 아직 없다. 올린 기록이 없으면 None
fn waiting(git: &Git, vault: &Path, branch: &str, base: &str) -> Option<bool> {
    let reference = format!("refs/remotes/{REMOTE}/{branch}");
    if !has_ref(git, vault, &reference) {
        return None;
    }
    if !is_ancestor(git, vault, &reference, base) {
        return Some(false);
    }
    let upstream = format!("refs/remotes/{REMOTE}/{base}");
    if !has_ref(git, vault, &upstream) {
        return Some(true);
    }
    let landed = crate::sync::landed_in(git, vault, &reference, &upstream).unwrap_or(false);
    Some(!is_ancestor(git, vault, &reference, &upstream) && !landed)
}

/// 내 수정이 실려 갈 요청 — 내가 연 수정 요청, 없으면 팀 확인 중인 위키화(승인한 것이 기본 줄기에 병합돼 있다).
/// 팀에 들어갔거나 기본 줄기에서 빠진 내 수정 요청은 잊는다
pub fn pending_review(git: &Git, vault: &Path, base: &str) -> Option<EditShare> {
    if let Some(own) = read_edit_share(vault) {
        if waiting(git, vault, &own.branch, base) == Some(false) {
            forget(vault);
        } else {
            return Some(own);
        }
    }
    let size = |branch: &str| -> u64 {
        git.run(
            vault,
            &[
                "rev-list",
                "--count",
                &format!("refs/remotes/{REMOTE}/{branch}"),
            ],
        )
        .ok()
        .and_then(|out| out.trim().parse().ok())
        .unwrap_or(0)
    };
    // 여럿이면 가장 나중 것 — 앞선 위키화를 품고 있다
    team_reviews(vault)
        .into_iter()
        .filter(|(branch, _)| waiting(git, vault, branch, base) == Some(true))
        .map(|(branch, review)| EditShare {
            number: review.number,
            url: review.url,
            branch,
        })
        .max_by_key(|share| size(&share.branch))
}

/// 화면에 보일 요청 상태. 안 올린 작업이 없으면(팀이 합쳤거나 다른 길로 올라갔다) 기억을 지운다
pub fn edit_share_state(git: &Git, vault: &Path, ahead: u32) -> Option<SharedReview> {
    if ahead == 0 {
        forget(vault);
        return None;
    }
    let Ok(Some(branch)) = doki_vault::default_branch_of(git, vault) else {
        return read_edit_share(vault).map(|share| SharedReview {
            url: share.url,
            unsent: ahead,
        });
    };
    let share = pending_review(git, vault, branch)?;
    // 요청 뒤에 내가 새로 만든 커밋만 — 팀 변경을 받으며 생긴 병합 커밋·팀 커밋은 새 수정이 아니다
    let unsent = git
        .run(
            vault,
            &[
                "rev-list",
                "--count",
                "--no-merges",
                branch,
                &format!("^refs/remotes/{REMOTE}/{}", share.branch),
                &format!("^refs/remotes/{REMOTE}/{branch}"),
            ],
        )
        .ok()
        .and_then(|out| out.trim().parse().ok())
        .unwrap_or(ahead);
    Some(SharedReview {
        url: share.url,
        unsent,
    })
}

/// `app/edits-2026-09-24-1405` — 이미 올린 적 있는 이름이면 `-2`·`-3`(남아 있는 옛 요청 브랜치에 밀어 넣으면 거절된다)
fn branch_name(git: &Git, vault: &Path, stamp: &str) -> String {
    let base = format!("app/edits-{stamp}");
    let taken = |name: &str| has_ref(git, vault, &format!("refs/remotes/{REMOTE}/{name}"));
    if !taken(&base) {
        return base;
    }
    (2u32..)
        .map(|n| format!("{base}-{n}"))
        .find(|name| !taken(name))
        .unwrap_or(base)
}

// ui-hangul-ignore: 팀에 여는 요청 제목·본문 — 볼트 데이터처럼 화면 언어와 따로 간다(D8)
fn title_of(files: &[String]) -> String {
    match files {
        [] => "edit: 내 수정".into(),
        [one] => format!("edit: {one}"),
        [first, rest @ ..] => format!("edit: {first} 외 {}개", rest.len()),
    }
}

// ui-hangul-ignore: 팀에 여는 요청 본문 — 볼트 데이터(D8)
fn body_of(files: &[String]) -> String {
    let mut lines = vec![
        "Doki 앱에서 고친 문서다. 확인하고 합친다.".to_string(),
        String::new(),
    ];
    lines.extend(files.iter().map(|f| format!("- {f}")));
    lines.join("\n")
}

/// 보낸 결과 — added = 열어 둔 요청에 더했다
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shared {
    pub share: EditShare,
    pub added: bool,
}

pub fn share_edits(
    git: &Git,
    vault: &Path,
    files: &[String],
    deps: &dyn ShareDeps,
) -> Result<Shared, ShareFailure> {
    let remote = read_remote(git, vault).ok_or(ShareFailure::NotLinked)?;
    // 승인 보내기·지금 올리기와 같은 문 — 공개 저장소면 올리기 전에 막는다
    if deps.is_public(&remote.web_url) == Some(true) {
        return Err(ShareFailure::PublicRepo);
    }
    let base = doki_vault::default_branch_of(git, vault)
        .ok()
        .flatten()
        .ok_or(ShareFailure::NoDefaultBranch)?;
    let push = |remote_branch: &str| {
        deps.push(base, remote_branch)
            .map_err(|reason| ShareFailure::Push { reason })
    };

    // 팀 확인 중인 위키화가 기본 줄기에 들어 있으면 수정도 그 요청에 싣는다 — 열려 있는지 물어본 뒤에만
    let carrier = pending_review(git, vault, base);
    let own = read_edit_share(vault);
    if let Some(carrier) = carrier.filter(|_| own.is_none()) {
        match deps.is_open(&remote.url, carrier.number) {
            None => return Err(ShareFailure::DraftPrUnknown),
            Some(true) => {
                push(&carrier.branch)?;
                return Ok(Shared {
                    share: carrier,
                    added: true,
                });
            }
            Some(false) => {}
        }
    }

    let open = match &own {
        None => false,
        // 열려 있는지 모르는 채 새로 열면 같은 수정이 두 요청에 실린다
        Some(before) => deps
            .is_open(&remote.url, before.number)
            .ok_or(ShareFailure::EditPrUnknown)?,
    };
    if let Some(before) = own.filter(|_| open) {
        push(&before.branch)?;
        return Ok(Shared {
            share: before,
            added: true,
        });
    }
    let branch = branch_name(git, vault, &deps.stamp());
    push(&branch)?;
    let opened = deps
        .open_pull_request(&NewPullRequest {
            url: &remote.url,
            branch: &branch,
            base,
            title: &title_of(files),
            body: &body_of(files),
        })
        .map_err(|reason| ShareFailure::Github { reason })?;
    let share = EditShare {
        branch,
        number: opened.number,
        url: opened.url,
    };
    if let Err(err) = remember(vault, &share) {
        eprintln!("[doki] could not remember the edit request: {err}");
    }
    Ok(Shared {
        share,
        added: false,
    })
}
