//! 시작 체크리스트(journey)·트리 배지(vault_changes)·기본 줄기 되돌리기(restore) — Electron 판 journey·git-status·sync-service(restoreVault) 테스트 사례(AC-50).
//! 되돌리기는 팀 받기와 같은 git 길(`doki-github` sync)이라 그 크레이트를 시험 전용으로 불러 쓴다. ui-hangul-ignore: 테스트 주석

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use doki_git::{Git, GitRuntime, SpawnOpts, host_target};
use doki_github::sync::{RestoreOutcome, RestoreRefusal, restore_vault};
use doki_vault::{
    INGEST_LOCK, Journey, VaultFileChange, parse_porcelain, read_journey, vault_changes,
};

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../src-tauri/resources/git")
        .join(host_target());
    let tmp = std::env::temp_dir().join("doki-vault-journey-empty.gitconfig");
    fs::write(&tmp, "").unwrap();
    let mut base: BTreeMap<String, String> = std::env::vars().collect();
    base.retain(|k, _| !k.starts_with("GIT_"));
    for key in ["GIT_CONFIG_GLOBAL", "GIT_CONFIG_SYSTEM"] {
        base.insert(key.into(), tmp.to_string_lossy().into_owned());
    }
    Git::new(
        GitRuntime::from_root(root).expect("run node scripts/fetch-git.mjs"),
        base.into_iter().collect(),
    )
    .unwrap()
}

fn commit_all(git: &Git, dir: &Path, message: &str) {
    git.run(dir, &["add", "-A"]).unwrap();
    git.run(
        dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            message,
        ],
    )
    .unwrap();
}

/// 네트워크 명령(push·fetch·clone)은 `run` 이 받지 않는다 — 로컬 bare 라 로그인 없이 돈다
fn net(git: &Git, dir: &Path, args: &[&str]) {
    git.spawn(dir, args, &SpawnOpts::default()).unwrap();
}

fn out(git: &Git, dir: &Path, args: &[&str]) -> String {
    git.run(dir, args).unwrap().trim().to_string()
}

/// 뼈대 full 보관함 + 첫 커밋(main)
fn init_vault(git: &Git, dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    for d in ["wiki", "raw", "Clippings", "templates"] {
        fs::create_dir_all(dir.join(d)).unwrap();
        fs::write(dir.join(d).join(".gitkeep"), "").unwrap();
    }
    fs::write(dir.join("VAULT_RULES.md"), "# rules\n").unwrap();
    fs::write(dir.join("wiki/INDEX.md"), "# 목차\n").unwrap();
    git.run(dir, &["init", "-q", "-b", "main"]).unwrap();
    commit_all(git, dir, "chore: create vault");
}

fn journey(clippings: u32, ingested: bool, merged: bool) -> Journey {
    Journey {
        clippings,
        ingested,
        merged,
    }
}

// ---- journey ----

#[test]
fn journey_reads_material_ingest_merge_and_undo_from_git() {
    let git = git();
    let tmp = tempfile::tempdir().unwrap();
    let vault = tmp.path();
    init_vault(&git, vault);
    // .gitkeep 같은 점 파일은 자료로 세지 않는다
    assert_eq!(read_journey(&git, vault), journey(0, false, false));

    fs::write(vault.join("Clippings/note.md"), "# note\n").unwrap();
    assert_eq!(read_journey(&git, vault), journey(1, false, false));

    let branch = "app/ingest-2026-09-16";
    git.run(vault, &["checkout", "-q", "-b", branch]).unwrap();
    commit_all(&git, vault, "ingest");
    assert_eq!(read_journey(&git, vault), journey(1, true, false));

    git.run(vault, &["checkout", "-q", "main"]).unwrap();
    let before = out(&git, vault, &["rev-parse", "main"]);
    git.run(
        vault,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "merge",
            "--no-ff",
            "-q",
            "-m",
            &format!("merge: {branch}"),
            branch,
        ],
    )
    .unwrap();
    assert_eq!(read_journey(&git, vault), journey(1, true, true));

    git.run(vault, &["reset", "-q", "--hard", &before]).unwrap();
    // 병합을 되돌려도 위키화한 브랜치는 남아 있다(자료 파일은 병합과 함께 사라진다)
    assert_eq!(read_journey(&git, vault), journey(0, true, false));
}

#[test]
fn journey_without_a_git_record_is_all_empty() {
    let git = git();
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("Clippings")).unwrap();
    fs::write(tmp.path().join("Clippings/a.md"), "a").unwrap();
    assert_eq!(read_journey(&git, tmp.path()), journey(1, false, false));
}

// ---- 트리 배지 ----

/// `-z` 출력 — 기록마다 NUL 하나
fn z(records: &[&str]) -> String {
    records.iter().map(|r| format!("{r}\0")).collect()
}

fn map(pairs: &[(&str, VaultFileChange)]) -> BTreeMap<String, VaultFileChange> {
    pairs.iter().map(|(k, v)| ((*k).to_string(), *v)).collect()
}

#[test]
fn porcelain_splits_changed_and_new() {
    use VaultFileChange::{Changed, New};
    assert_eq!(
        parse_porcelain(&z(&["?? 새글.md", " M wiki/INDEX.md", "M  raw/a.md"])),
        map(&[
            ("새글.md", New),
            ("wiki/INDEX.md", Changed),
            ("raw/a.md", Changed)
        ])
    );
}

#[test]
fn porcelain_keeps_spaces_and_hangul_whole() {
    assert_eq!(
        parse_porcelain(&z(&["?? areas/회의 기록 2026.md"])),
        map(&[("areas/회의 기록 2026.md", VaultFileChange::New)])
    );
}

// 회귀: `-unormal` 이면 미추적 폴더가 `?? 새 폴더/` 한 줄로 접혀 그 안의 파일에 배지가 안 붙었다
#[test]
fn porcelain_lists_files_inside_a_new_folder_one_by_one() {
    use VaultFileChange::New;
    assert_eq!(
        parse_porcelain(&z(&["?? 새 폴더/바로.md", "?? 새 폴더/안/노트.md"])),
        map(&[("새 폴더/바로.md", New), ("새 폴더/안/노트.md", New)])
    );
}

#[test]
fn porcelain_skips_deleted_and_ignored() {
    assert!(
        parse_porcelain(&z(&[" D 지움.md", "D  색인에서 지움.md", "!! ignored.md"])).is_empty()
    );
}

// `DU` 는 우리가 지웠고 상대 것이 작업본에 있다 — 행이 있는 파일이라 지워졌다고 말하면 안 된다
#[test]
fn porcelain_treats_merge_conflicts_as_changed() {
    use VaultFileChange::Changed;
    assert_eq!(
        parse_porcelain(&z(&["DU 충돌.md", "UU 둘다.md"])),
        map(&[("충돌.md", Changed), ("둘다.md", Changed)])
    );
}

#[test]
fn porcelain_gives_one_meaning_for_index_and_worktree_edits() {
    use VaultFileChange::{Changed, New};
    assert_eq!(
        parse_porcelain(&z(&["MM a.md", "AM b.md"])),
        map(&[("a.md", Changed), ("b.md", New)])
    );
}

#[test]
fn porcelain_of_nothing_is_empty() {
    assert!(parse_porcelain("").is_empty());
    assert!(parse_porcelain("\0").is_empty());
}

#[test]
fn vault_changes_reads_the_real_work_tree() {
    use VaultFileChange::{Changed, New};
    let git = git();
    let tmp = tempfile::tempdir().unwrap();
    let vault = tmp.path();
    init_vault(&git, vault);
    assert!(vault_changes(&git, vault).is_empty());

    fs::write(vault.join("wiki/INDEX.md"), "# 목차\n\n고침\n").unwrap();
    fs::create_dir_all(vault.join("새 폴더")).unwrap();
    fs::write(vault.join("새 폴더/글 하나.md"), "새 글\n").unwrap();
    fs::remove_file(vault.join("VAULT_RULES.md")).unwrap();
    assert_eq!(
        vault_changes(&git, vault),
        map(&[("wiki/INDEX.md", Changed), ("새 폴더/글 하나.md", New)])
    );
}

#[test]
fn vault_changes_outside_a_git_repo_is_empty_not_an_error() {
    let git = git();
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("a.md"), "a").unwrap();
    assert!(vault_changes(&git, tmp.path()).is_empty());
}

// ---- 되돌리기 ----

struct Team {
    _tmp: tempfile::TempDir,
    mine: PathBuf,
    mate: PathBuf,
}

/// 팀 저장소 하나(로컬 bare)에 붙은 두 컴퓨터 — 내 보관함과 동료 보관함
fn team(git: &Git) -> Team {
    let tmp = tempfile::tempdir().unwrap();
    // Windows 의 `\\?\` 꼴 경로는 git 이 원격 주소로 읽지 못한다 — 보통 꼴로 푼다
    let root = dunce::canonicalize(tmp.path()).unwrap();
    let bare = root.join("team.git");
    let mine = root.join("mine");
    fs::create_dir_all(&bare).unwrap();
    git.run(&bare, &["init", "-q", "--bare", "-b", "main"])
        .unwrap();
    init_vault(git, &mine);
    let bare_path = bare.to_string_lossy().into_owned();
    git.run(&mine, &["remote", "add", "origin", &bare_path])
        .unwrap();
    net(git, &mine, &["push", "-q", "-u", "origin", "main"]);
    net(git, &root, &["clone", "-q", &bare_path, "mate"]);
    let mate = root.join("mate");
    git.run(&mate, &["config", "user.name", "mate"]).unwrap();
    git.run(&mate, &["config", "user.email", "mate@t"]).unwrap();
    Team {
        _tmp: tmp,
        mine,
        mate,
    }
}

/// 다른 도구가 만든 브랜치 — 새 브랜치로 옮겨 파일 하나를 커밋한다
fn work_on(git: &Git, dir: &Path, branch: &str, file: &str, text: &str) {
    git.run(dir, &["switch", "-q", "-c", branch]).unwrap();
    fs::write(dir.join(file), text).unwrap();
    commit_all(git, dir, &format!("work on {branch}"));
}

/// 다른 도구(CLI promote)가 만든 브랜치를 올려 PR 로 둔다 — 그 위에 앱이 편집을 자동 저장했다
fn promote_with_app_edit(git: &Git, mine: &Path) {
    work_on(
        git,
        mine,
        "ingest/promote",
        "wiki/promoted.md",
        "# 올린 문서\n",
    );
    net(git, mine, &["push", "-q", "-u", "origin", "ingest/promote"]);
    fs::write(mine.join("Clippings/draft.md"), "# 앱에서 쓴 글\n").unwrap();
    commit_all(git, mine, "edit: draft");
}

fn merge_pr(git: &Git, mate: &Path, branch: &str) {
    net(git, mate, &["fetch", "-q", "origin"]);
    git.run(
        mate,
        &[
            "merge",
            "-q",
            "--no-ff",
            "-m",
            "merge pr",
            &format!("origin/{branch}"),
        ],
    )
    .unwrap();
    net(git, mate, &["push", "-q", "origin", "main"]);
}

fn branch(git: &Git, dir: &Path) -> String {
    out(git, dir, &["branch", "--show-current"])
}

fn idle() -> bool {
    false
}

fn files(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn restore_asks_first_and_changes_nothing_without_confirmation() {
    let git = git();
    let t = team(&git);
    promote_with_app_edit(&git, &t.mine);
    // 저장 안 한 편집도 있다 — 미리보기는 그것을 커밋하지도 건드리지도 않는다
    fs::write(t.mine.join("Clippings/draft.md"), "# 고쳐 쓴 글\n").unwrap();
    let head = out(&git, &t.mine, &["rev-parse", "HEAD"]);
    let status = out(&git, &t.mine, &["status", "--porcelain"]);
    let branches = out(&git, &t.mine, &["branch", "--list"]);

    let result = restore_vault(&git, &t.mine, false, &idle);
    assert_eq!(
        result,
        RestoreOutcome::Confirm {
            carried: files(&["Clippings/draft.md"]),
            awaiting: files(&["wiki/promoted.md"]),
        }
    );
    assert_eq!(branch(&git, &t.mine), "ingest/promote");
    assert_eq!(out(&git, &t.mine, &["rev-parse", "HEAD"]), head);
    assert_eq!(out(&git, &t.mine, &["status", "--porcelain"]), status);
    assert_eq!(out(&git, &t.mine, &["branch", "--list"]), branches);
    assert_eq!(
        fs::read_to_string(t.mine.join("Clippings/draft.md")).unwrap(),
        "# 고쳐 쓴 글\n"
    );
}

#[test]
fn restore_confirmed_goes_home_carries_edits_and_keeps_the_old_branch() {
    let git = git();
    let t = team(&git);
    promote_with_app_edit(&git, &t.mine);
    let result = restore_vault(&git, &t.mine, true, &idle);
    assert!(matches!(result, RestoreOutcome::Done { .. }), "{result:?}");
    assert_eq!(branch(&git, &t.mine), "main");
    assert!(t.mine.join("Clippings/draft.md").exists());
    assert!(!t.mine.join("wiki/promoted.md").exists());
    assert!(out(&git, &t.mine, &["branch", "--list", "ingest/promote"]).contains("ingest/promote"));
}

#[test]
fn restore_saves_unsaved_edits_and_carries_them() {
    let git = git();
    let t = team(&git);
    promote_with_app_edit(&git, &t.mine);
    fs::write(t.mine.join("Clippings/draft.md"), "# 고쳐 쓴 글\n").unwrap();
    let result = restore_vault(&git, &t.mine, true, &idle);
    assert!(matches!(result, RestoreOutcome::Done { .. }), "{result:?}");
    assert_eq!(
        fs::read_to_string(t.mine.join("Clippings/draft.md")).unwrap(),
        "# 고쳐 쓴 글\n"
    );
}

#[test]
fn restore_does_not_ask_when_the_work_already_landed_in_the_team() {
    let git = git();
    let t = team(&git);
    promote_with_app_edit(&git, &t.mine);
    merge_pr(&git, &t.mate, "ingest/promote");
    assert_eq!(
        restore_vault(&git, &t.mine, false, &idle),
        RestoreOutcome::Done {
            carried: files(&["Clippings/draft.md"]),
            awaiting: vec![],
        }
    );
    assert!(t.mine.join("wiki/promoted.md").exists());
    assert!(t.mine.join("Clippings/draft.md").exists());
}

#[test]
fn restore_refuses_work_that_only_exists_on_this_computer() {
    let git = git();
    let t = team(&git);
    work_on(
        &git,
        &t.mine,
        "docs/local",
        "wiki/local.md",
        "# 안 올린 문서\n",
    );
    let result = restore_vault(&git, &t.mine, true, &idle);
    assert_eq!(
        result,
        RestoreOutcome::Refused {
            reason: RestoreRefusal::Local {
                files: files(&["wiki/local.md"])
            }
        }
    );
    assert_eq!(branch(&git, &t.mine), "docs/local");
}

#[test]
fn restore_refuses_when_the_carried_edit_touches_a_document_under_review() {
    let git = git();
    let t = team(&git);
    work_on(
        &git,
        &t.mine,
        "ingest/promote",
        "wiki/promoted.md",
        "# 올린 문서\n",
    );
    net(
        &git,
        &t.mine,
        &["push", "-q", "-u", "origin", "ingest/promote"],
    );
    fs::write(t.mine.join("wiki/promoted.md"), "# 올린 문서\n\n고친 줄\n").unwrap();
    commit_all(&git, &t.mine, "edit: promoted");
    let head = out(&git, &t.mine, &["rev-parse", "HEAD"]);

    assert_eq!(
        restore_vault(&git, &t.mine, true, &idle),
        RestoreOutcome::Refused {
            reason: RestoreRefusal::Carry
        }
    );
    assert_eq!(branch(&git, &t.mine), "ingest/promote");
    assert_eq!(out(&git, &t.mine, &["rev-parse", "HEAD"]), head);
    assert_eq!(out(&git, &t.mine, &["status", "--porcelain"]), "");
}

#[test]
fn restore_on_the_default_branch_has_nothing_to_do() {
    let git = git();
    let t = team(&git);
    assert_eq!(
        restore_vault(&git, &t.mine, false, &idle),
        RestoreOutcome::Done {
            carried: vec![],
            awaiting: vec![]
        }
    );
    assert_eq!(branch(&git, &t.mine), "main");
}

#[test]
fn restore_refuses_a_draft_waiting_for_approval() {
    let git = git();
    let t = team(&git);
    work_on(&git, &t.mine, "app/ingest-2026-12-01", "wiki/a.md", "# a\n");
    assert_eq!(
        restore_vault(&git, &t.mine, true, &idle),
        RestoreOutcome::Refused {
            reason: RestoreRefusal::Draft
        }
    );
    assert_eq!(branch(&git, &t.mine), "app/ingest-2026-12-01");
}

#[test]
fn restore_refuses_while_something_is_using_the_vault() {
    let git = git();
    let t = team(&git);
    work_on(&git, &t.mine, "docs/x", "wiki/x.md", "# x\n");
    assert_eq!(
        restore_vault(&git, &t.mine, true, &|| true),
        RestoreOutcome::Refused {
            reason: RestoreRefusal::Busy
        }
    );
    // 위키화가 남긴 잠금 파일도 같다
    fs::create_dir_all(t.mine.join(INGEST_LOCK).parent().unwrap()).unwrap();
    fs::write(t.mine.join(INGEST_LOCK), "").unwrap();
    assert_eq!(
        restore_vault(&git, &t.mine, true, &idle),
        RestoreOutcome::Refused {
            reason: RestoreRefusal::Busy
        }
    );
    assert_eq!(branch(&git, &t.mine), "docs/x");
}

#[test]
fn restore_refuses_when_there_is_no_git_record() {
    let git = git();
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(
        restore_vault(&git, tmp.path(), true, &idle),
        RestoreOutcome::Refused {
            reason: RestoreRefusal::NoDefaultBranch
        }
    );
}

#[test]
fn restore_refuses_waiting_conflicts() {
    let git = git();
    let t = team(&git);
    // 같은 줄을 둘이 고쳐 받기가 충돌로 멈춘 상태를 만든다
    fs::write(t.mate.join("wiki/INDEX.md"), "# 팀 목차\n").unwrap();
    commit_all(&git, &t.mate, "mate edits index");
    net(&git, &t.mate, &["push", "-q", "origin", "main"]);
    work_on(&git, &t.mine, "docs/y", "wiki/INDEX.md", "# 내 목차\n");
    net(&git, &t.mine, &["fetch", "-q", "origin"]);
    let merged = git.run(
        &t.mine,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "merge",
            "--no-edit",
            "origin/main",
        ],
    );
    assert!(merged.is_err(), "충돌이 나야 한다");
    assert_eq!(
        restore_vault(&git, &t.mine, true, &idle),
        RestoreOutcome::Refused {
            reason: RestoreRefusal::Pick
        }
    );
}
