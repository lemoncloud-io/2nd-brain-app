//! 설정의 "보관함 상태 되돌리기" — 기본 줄기로 돌아간다(Electron 판 `sync-service.ts` `restoreVault`). 무엇도 숨은 브랜치에 두고 떠나지 않는다:
//! 앱이 남긴 편집은 챙겨 오고, 팀이 확인 중인 작업(올려 둔 브랜치)은 무엇이 잠시 안 보이게 되는지 먼저 돌려준 뒤
//! `confirmed` 로 다시 불렀을 때만 떠난다. 이 컴퓨터에만 있는 남의 작업이 있으면 거절한다.
//! 거절은 종류로 돌려주고 문장은 렌더러 사전(`syncMain.restore*`)이 만든다. ui-hangul-ignore: 개발자 주석

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use doki_git::{Git, GitError, SpawnOpts};
use doki_vault::{default_branch_of, is_work_branch};
use serde::Serialize;

use super::{
    Home, answers, current_branch, foreign_landed, locked_by_ingest, mid_operation,
    pending_conflicts, return_home, stranded_commits, zero_split,
};
use crate::remote::{REMOTE, read_remote};

/// 되돌리기를 하지 않은 이유 — `no-vault`·`read-only-folder`·`git-missing` 은 명령이, 나머지는 여기서
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum RestoreRefusal {
    NoVault,
    ReadOnlyFolder,
    GitMissing,
    /// 기본 줄기를 알 수 없다 — 기록이 없거나 온전하지 않다
    NoDefaultBranch,
    /// 승인을 기다리는 위키 초안이 있다
    Draft,
    /// 고르기를 기다리는 충돌이 있다
    Pick,
    /// 다른 도구가 되감기·병합을 하다 멈췄다
    Foreign,
    /// 위키화·확정이 보관함을 쓰는 중이다
    Busy,
    /// 이 컴퓨터에만 있는 남의 작업이 있다 — 되돌리면 앱에서 안 보인다
    Local {
        files: Vec<String>,
    },
    /// 새로 만든 파일이 팀 문서와 이름이 같아 옮길 수 없다
    Switch,
    /// 앱에서 고친 문서가 팀이 확인 중인 문서에 걸려 챙겨 올 수 없다
    Carry,
    Failed {
        detail: String,
    },
}

/// 되돌리기 결과 — carried = 앱에서 고쳐 두었다가 기본 줄기로 챙겨 온 문서 · awaiting = 팀이 받아들일 때까지 안 보이는 문서.
/// `confirm` 은 아직 떠나지 않았다 — 사람이 보고 다시 눌러야 떠난다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum RestoreOutcome {
    Done {
        carried: Vec<String>,
        awaiting: Vec<String>,
    },
    Confirm {
        carried: Vec<String>,
        awaiting: Vec<String>,
    },
    Refused {
        reason: RestoreRefusal,
    },
}

const FETCH_TIMEOUT: Duration = Duration::from_secs(60);

/// 떠나기 전에 보는 것 — carry = 앱이 남긴 커밋(챙겨 온다) · foreign = 다른 도구가 만든 커밋 · landed = 그 작업이 팀에 들어갔나
struct Survey {
    carry: Vec<String>,
    foreign: Vec<String>,
    carried: Vec<String>,
    awaiting: Vec<String>,
    landed: bool,
}

fn survey(git: &Git, vault: &Path, held: &str, upstream: &str) -> Result<Survey, GitError> {
    let (carry, foreign) = stranded_commits(git, vault, held, upstream)?;
    let carried = touched_by(git, vault, &carry)?;
    let landed = foreign_landed(git, vault, &foreign, upstream)?;
    let awaiting = if landed {
        vec![]
    } else {
        touched_by(git, vault, &foreign)?
    };
    Ok(Survey {
        carry,
        foreign,
        carried,
        awaiting,
        landed,
    })
}

/// 저장하지 않은 편집(추적 중인 파일의 수정·삭제)의 이름 — 읽기만 한다. 떠날 때 save_edits 가 넣지 못하는 경로
/// (서브모듈·풀린 심링크)는 같은 기준으로 뺀다
fn unsaved_edits(git: &Git, vault: &Path) -> Result<Vec<String>, GitError> {
    Ok(zero_split(&git.run(
        vault,
        &["diff", "-z", "--name-only", "--no-renames", "HEAD"],
    )?)
    .into_iter()
    .filter(|rel| doki_ingest::prepare::committable(vault, rel))
    .collect())
}

fn refused(reason: RestoreRefusal) -> RestoreOutcome {
    RestoreOutcome::Refused { reason }
}

fn has_ref(git: &Git, vault: &Path, name: &str) -> Result<bool, GitError> {
    answers(git, vault, &["rev-parse", "--verify", "--quiet", name])
}

/// 커밋들이 바꾼 파일(보관함 상대 경로) — 무엇이 옮겨 가고 무엇이 잠시 안 보이는지 이름으로 말한다
fn touched_by(git: &Git, vault: &Path, refs: &[String]) -> Result<Vec<String>, GitError> {
    let mut files = BTreeSet::new();
    for commit in refs {
        let out = git.run(
            vault,
            &[
                "diff-tree",
                "-z",
                "--no-commit-id",
                "--name-only",
                "-r",
                "--no-renames",
                commit,
            ],
        )?;
        files.extend(zero_split(&out));
    }
    Ok(files.into_iter().collect())
}

/// `busy` = 앱이 쥔 보관함 활동(위키화·확정·노트 쓰기) — 위키화가 남긴 잠금 파일은 여기서 본다.
/// 호출하는 쪽이 보관함 git 줄(`vault_git_lock`)을 쥐고 부른다
pub fn restore_vault(
    git: &Git,
    vault: &Path,
    confirmed: bool,
    busy: &dyn Fn() -> bool,
) -> RestoreOutcome {
    match restore_inner(git, vault, confirmed, busy) {
        Ok(outcome) => outcome,
        Err(detail) => {
            eprintln!("[doki] restore failed: {detail}");
            refused(RestoreRefusal::Failed { detail })
        }
    }
}

fn restore_inner(
    git: &Git,
    vault: &Path,
    confirmed: bool,
    busy: &dyn Fn() -> bool,
) -> Result<RestoreOutcome, String> {
    let g = |err: GitError| err.to_string();
    let locked = || busy() || locked_by_ingest(vault);
    let current = current_branch(git, vault);
    let default_branch = match &current {
        None => None,
        Some(_) => default_branch_of(git, vault).map_err(g)?,
    };
    let (Some(current), Some(default_branch)) = (current.as_deref(), default_branch) else {
        return Ok(refused(RestoreRefusal::NoDefaultBranch));
    };
    if current == default_branch {
        return Ok(RestoreOutcome::Done {
            carried: vec![],
            awaiting: vec![],
        });
    }
    if is_work_branch(current) {
        return Ok(refused(RestoreRefusal::Draft));
    }
    if !pending_conflicts(git, vault).is_empty() {
        return Ok(refused(RestoreRefusal::Pick));
    }
    if mid_operation(git, vault).map_err(g)? {
        return Ok(refused(RestoreRefusal::Foreign));
    }
    if locked() {
        return Ok(refused(RestoreRefusal::Busy));
    }
    // 브랜치 이름이 없으면(특정 커밋에 멈춰 있음) 그 커밋을 그대로 가리킨다
    let detached = current.is_empty();
    let held = if detached {
        git.run(vault, &["rev-parse", "HEAD"])
            .map_err(g)?
            .trim()
            .to_string()
    } else {
        current.to_string()
    };
    let has_remote = read_remote(git, vault).is_some();
    // 팀에 들어갔는지를 최신으로 판정한다 — 연결이 없거나 끊겨도 마지막으로 받은 기록으로 계속한다
    if has_remote {
        let opts = SpawnOpts {
            timeout: FETCH_TIMEOUT,
            ..SpawnOpts::default()
        };
        let _ = git.spawn(vault, &["fetch", REMOTE, default_branch], &opts);
        if !detached {
            let _ = git.spawn(vault, &["fetch", REMOTE, &held], &opts);
        }
    }
    if locked() {
        return Ok(refused(RestoreRefusal::Busy));
    }
    let remote_default = format!("{REMOTE}/{default_branch}");
    let upstream = if has_remote && has_ref(git, vault, &remote_default).map_err(g)? {
        remote_default
    } else {
        default_branch.to_string()
    };
    let mut survey = survey(git, vault, &held, &upstream).map_err(g)?;
    if !survey.landed {
        let shared_ref = format!("{REMOTE}/{held}");
        let shared = !detached && has_ref(git, vault, &shared_ref).map_err(g)?;
        let mut local_only = Vec::new();
        for hash in &survey.foreign {
            if !shared
                || !answers(
                    git,
                    vault,
                    &["merge-base", "--is-ancestor", hash, &shared_ref],
                )
                .map_err(g)?
            {
                local_only.push(hash.clone());
            }
        }
        if !local_only.is_empty() {
            return Ok(refused(RestoreRefusal::Local {
                files: touched_by(git, vault, &local_only).map_err(g)?,
            }));
        }
        // 확인 전에는 아무것도 바꾸지 않는다 — 저장 안 한 편집은 저장하지 않고 이름만 챙겨 보여 준다
        if !confirmed {
            let mut carried: BTreeSet<String> = survey.carried.into_iter().collect();
            carried.extend(unsaved_edits(git, vault).map_err(g)?);
            return Ok(RestoreOutcome::Confirm {
                carried: carried.into_iter().collect(),
                awaiting: survey.awaiting,
            });
        }
    }
    // 떠나기로 했다 — 저장 안 한 편집을 남기고, 그것까지 넣어 다시 센다
    doki_ingest::prepare::save_edits(git, vault).map_err(|oops| oops.0)?;
    survey = self::survey(git, vault, &held, &upstream).map_err(g)?;
    let Survey {
        carry,
        carried,
        awaiting,
        ..
    } = survey;
    match return_home(git, vault, &held, default_branch, &upstream, &carry).map_err(g)? {
        Home::SwitchBlocked => Ok(refused(RestoreRefusal::Switch)),
        Home::CarryFailed => Ok(refused(RestoreRefusal::Carry)),
        Home::Arrived => Ok(RestoreOutcome::Done { carried, awaiting }),
    }
}
