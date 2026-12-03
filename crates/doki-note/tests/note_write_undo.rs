//! 채팅 노트 쓰기·되돌리기(AC-22) — Electron 판 `note-run.test.ts`·`doc-changes.test.ts` 를 옮겼다. 범위 밖 변경은 되돌리고
//! 추적 파일만 `note:` 커밋 하나로 남기며, 카드는 통째로·고친 곳 하나씩 `undo:` 커밋으로 되돌린다. 앱 번들 git 으로 돈다.
//! ui-hangul-ignore: 테스트 픽스처 본문

use std::any::Any;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use doki_git::{Git, GitRuntime, host_target};
use doki_ingest::queue::vault_key;
use doki_note::{
    Activity, Blocked, ChangeKind, ChangeSet, ChangeSince, ChangeState, ChangesUnavailable,
    DocChanges, Holder, HunkRejectOutcome, HunkReview, NoteDesk, NoteRefusal, NoteRuns,
    NoteUndoOutcome, PreparedNote, ReadonlyReason, mark_pruned,
};

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../src-tauri/resources/git")
        .join(host_target());
    let empty = std::env::temp_dir().join("doki-note-empty.gitconfig");
    fs::write(&empty, "").unwrap();
    let mut base: BTreeMap<String, String> = std::env::vars().collect();
    base.retain(|k, _| !k.starts_with("GIT_"));
    for key in ["GIT_CONFIG_GLOBAL", "GIT_CONFIG_SYSTEM"] {
        base.insert(key.into(), empty.to_string_lossy().into_owned());
    }
    Git::new(
        GitRuntime::from_root(root).expect("run node scripts/fetch-git.mjs"),
        base.into_iter().collect(),
    )
    .unwrap()
}

fn skeleton() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../resources/vault-kit/projects/doki-app/vault-skeleton")
}

/// 보관함 활동 칸 — 노트 칸과 위키화 칸
#[derive(Default, Clone)]
struct Act(Arc<Mutex<HashMap<PathBuf, Holder>>>);

struct Held(Arc<Mutex<HashMap<PathBuf, Holder>>>, PathBuf);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.lock().unwrap().remove(&self.1);
    }
}

impl Act {
    fn hold(&self, vault: &Path, holder: Holder) -> Result<Held, Holder> {
        let mut map = self.0.lock().unwrap();
        if let Some(h) = map.get(vault) {
            return Err(*h);
        }
        map.insert(vault.to_path_buf(), holder);
        Ok(Held(Arc::clone(&self.0), vault.to_path_buf()))
    }
}

impl Activity for Act {
    fn begin_note(&self, vault: &Path) -> Result<Box<dyn Any + Send>, Holder> {
        self.hold(vault, Holder::Note)
            .map(|h| Box::new(h) as Box<dyn Any + Send>)
    }
}

struct Fx {
    _tmp: tempfile::TempDir,
    vault: PathBuf,
    snapshots: PathBuf,
    git: Arc<Git>,
    act: Act,
    clock: Arc<Mutex<i64>>,
    desk: NoteDesk,
}

const DAY: i64 = 24 * 60 * 60 * 1000;
const NOW: i64 = 1_790_000_000_000;

fn fixture() -> Fx {
    let tmp = tempfile::tempdir().unwrap();
    // Windows 의 `\\?\` 꼴 경로는 git 이 읽지 못한다 — 보통 꼴로 푼다
    let root = dunce::canonicalize(tmp.path()).unwrap();
    let vault = root.join("vault");
    fs::create_dir(&vault).unwrap();
    let git = Arc::new(git());
    doki_vault::create_vault(&git, &vault, &skeleton(), None).expect("create vault");
    let snapshots = root.join("snapshots");
    let clock = Arc::new(Mutex::new(NOW));
    let at = Arc::clone(&clock);
    let act = Act::default();
    let desk = NoteDesk::new(
        NoteRuns::with_clock(&snapshots, move || *at.lock().unwrap()),
        Arc::clone(&git),
        Arc::default(),
        Arc::new(act.clone()),
    );
    let fx = Fx {
        _tmp: tmp,
        vault,
        snapshots,
        git,
        act,
        clock,
        desk,
    };
    fx.git_run(&["config", "user.name", "t"]);
    fx.git_run(&["config", "user.email", "t@t"]);
    fx.put(".gitignore", "private/\n");
    fx.put("wiki/page.md", "# 위키\n");
    fx.put("outputs/plan.md", "# 계획\n");
    fx.git_run(&["add", ".gitignore", "wiki/page.md", "outputs/plan.md"]);
    fx.git_run(&["commit", "-qm", "seed"]);
    fx.put("private/2026-09-16.md", "# 어제\n");
    fx
}

impl Fx {
    fn git_run(&self, args: &[&str]) -> String {
        self.git.run(&self.vault, args).unwrap().trim().to_string()
    }

    fn put(&self, rel: &str, text: &str) {
        let full = self.vault.join(rel);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, text).unwrap();
    }

    fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.vault.join(rel)).unwrap()
    }

    fn exists(&self, rel: &str) -> bool {
        self.vault.join(rel).exists()
    }

    fn subjects(&self) -> Vec<String> {
        self.git_run(&["log", "--format=%s"])
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn status(&self) -> String {
        self.git_run(&["status", "--porcelain"])
    }

    fn prepare(&self, conversation: &str) -> PreparedNote {
        self.desk
            .prepare(&self.vault, conversation)
            .unwrap_or_else(|r| panic!("readonly: {r:?}"))
    }

    fn records(&self) -> PathBuf {
        self.snapshots.join(vault_key(&self.vault))
    }
}

fn denied(rel: &str) -> Blocked {
    Blocked::Denied { rel: rel.into() }
}

fn sorted(mut lines: Vec<Blocked>) -> Vec<String> {
    let mut out: Vec<String> = lines.drain(..).map(|b| format!("{b:?}")).collect();
    out.sort();
    out
}

fn file<'a>(changes: &'a ChangeSet, rel: &str) -> &'a doki_note::ChangeFile {
    changes
        .files
        .iter()
        .find(|f| f.rel == rel)
        .unwrap_or_else(|| panic!("{rel} not in {changes:?}"))
}

#[test]
fn in_scope_notes_become_a_card_and_only_tracked_ones_one_note_commit() {
    let fx = fixture();
    let run = fx.prepare("c1");
    assert!(!run.ignored_only());
    fx.put("private/2026-09-17.md", "# 오늘\n");
    fx.put("private/2026-09-16.md", "# 어제\n\n- 미결\n");
    fx.put("outputs/plan.md", "# 계획\n\n- 할 일\n");
    fx.put("projects/voucher/outputs/memo.md", "# 메모\n");
    let changes = run.finish().expect("card");
    assert_eq!(changes.blocked, vec![]);
    let today = file(&changes, "private/2026-09-17.md");
    assert_eq!((today.kind, today.tracked), (ChangeKind::Created, false));
    let yesterday = file(&changes, "private/2026-09-16.md");
    assert_eq!(
        (yesterday.kind, yesterday.tracked),
        (ChangeKind::Edited, false)
    );
    let plan = file(&changes, "outputs/plan.md");
    assert_eq!((plan.kind, plan.tracked), (ChangeKind::Edited, true));
    // 추적 안 된 새 산출물도 무시되지 않으면 커밋에 든다
    let memo = file(&changes, "projects/voucher/outputs/memo.md");
    assert_eq!((memo.kind, memo.tracked), (ChangeKind::Created, true));
    assert!(
        fx.subjects()[0].starts_with("note: "),
        "{:?}",
        fx.subjects()
    );
    let mut committed: Vec<String> = fx
        .git_run(&["show", "--name-only", "--format=", "HEAD"])
        .lines()
        .map(str::to_string)
        .collect();
    committed.sort();
    assert_eq!(
        committed,
        ["outputs/plan.md", "projects/voucher/outputs/memo.md"]
    );
    assert_eq!(fx.status(), "");
}

#[test]
fn out_of_scope_edits_creations_and_deletions_are_reverted_and_kept_aside() {
    let fx = fixture();
    let mut run = fx.prepare("c1");
    fx.put("wiki/page.md", "# 엔진이 고침\n");
    fx.put("wiki/new.md", "# 엔진이 만듦\n");
    fx.put("private/notes.txt", "md 가 아니다");
    fs::remove_file(fx.vault.join("outputs/plan.md")).unwrap();
    run.saw(&fx.vault.join("wiki/new.md").to_string_lossy());
    run.saw("private/notes.txt");
    let changes = run.finish().expect("card");
    assert_eq!(changes.files, vec![]);
    assert_eq!(
        sorted(changes.blocked.clone()),
        sorted(vec![
            denied("wiki/page.md"),
            denied("wiki/new.md"),
            denied("private/notes.txt"),
            Blocked::Restored {
                rel: "outputs/plan.md".into()
            },
        ])
    );
    assert_eq!(fx.read("wiki/page.md"), "# 위키\n");
    assert_eq!(fx.read("outputs/plan.md"), "# 계획\n");
    assert!(!fx.exists("wiki/new.md") && !fx.exists("private/notes.txt"));
    assert_eq!(fx.status(), "");
    assert_eq!(fx.subjects()[0], "seed");
    let kept = fx.records().join(&changes.id).join("kept");
    assert_eq!(
        fs::read_to_string(kept.join("wiki/page.md")).unwrap(),
        "# 엔진이 고침\n"
    );
    assert_eq!(
        fs::read_to_string(kept.join("wiki/new.md")).unwrap(),
        "# 엔진이 만듦\n"
    );
}

#[test]
fn an_untracked_out_of_scope_file_from_before_is_not_deleted_but_reported() {
    let fx = fixture();
    fx.put("raw/dump.txt", "원본\n");
    let run = fx.prepare("c1");
    fx.put("raw/dump.txt", "원본에 덧붙임\n");
    let changes = run.finish().expect("card");
    assert_eq!(
        changes.blocked,
        vec![Blocked::Failed {
            rel: "raw/dump.txt".into()
        }]
    );
    assert_eq!(fx.read("raw/dump.txt"), "원본에 덧붙임\n");
}

#[cfg(unix)]
#[test]
fn a_new_file_written_through_a_folder_link_is_judged_where_it_really_is() {
    let fx = fixture();
    // 사람이 둔 링크 — 노트 자리 안에서 위키 폴더를 가리킨다
    std::os::unix::fs::symlink("../wiki", fx.vault.join("private/link")).unwrap();
    let mut run = fx.prepare("c1");
    fx.put("private/link/new.md", "# 링크 너머\n");
    run.saw(&fx.vault.join("private/link/new.md").to_string_lossy());
    let changes = run.finish().expect("card");
    assert!(!fx.exists("wiki/new.md"), "{changes:?}");
    assert!(changes.files.is_empty(), "{changes:?}");
}

#[test]
fn a_new_out_of_scope_file_is_removed_only_when_the_engine_wrote_it() {
    let fx = fixture();
    let run = fx.prepare("c1");
    fx.put("raw/사람이-넣은-자료.pdf", "pdf");
    let changes = run.finish().expect("card");
    assert_eq!(
        changes.blocked,
        vec![Blocked::NewFile {
            rel: "raw/사람이-넣은-자료.pdf".into()
        }]
    );
    assert_eq!(fx.read("raw/사람이-넣은-자료.pdf"), "pdf");

    let mut tools = fx.prepare("c1");
    tools.used("Read");
    tools.used("Write");
    fx.put("raw/by-shell.md", "# 셸로 만듦\n");
    assert_eq!(
        tools.finish().unwrap().blocked,
        vec![Blocked::NewFile {
            rel: "raw/by-shell.md".into()
        }]
    );

    // 셸을 썼으면 알리지 않은 새 파일도 엔진 것으로 본다
    let mut shell = fx.prepare("c1");
    shell.used("command");
    fx.put("wiki/by-shell.md", "# 셸로 만듦\n");
    assert_eq!(
        shell.finish().unwrap().blocked,
        vec![denied("wiki/by-shell.md")]
    );
    assert!(!fx.exists("wiki/by-shell.md"));
}

#[test]
fn a_new_ignore_rule_is_reverted_first_so_what_it_hid_is_judged_too() {
    let fx = fixture();
    let mut run = fx.prepare("c1");
    fx.put("raw/.gitignore", "*\n");
    fx.put("raw/sneaky.md", "# 숨긴 파일\n");
    run.saw("raw/sneaky.md");
    let changes = run.finish().expect("card");
    assert_eq!(
        sorted(changes.blocked),
        sorted(vec![denied("raw/.gitignore"), denied("raw/sneaky.md")])
    );
    assert!(!fx.exists("raw/.gitignore") && !fx.exists("raw/sneaky.md"));
}

#[test]
fn only_a_new_modified_time_is_not_a_change_and_nothing_changed_leaves_no_record() {
    let fx = fixture();
    fx.put("raw/dump.txt", "원본\n");
    let run = fx.prepare("c1");
    let file = fs::File::options()
        .write(true)
        .open(fx.vault.join("raw/dump.txt"))
        .unwrap();
    file.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(60))
        .unwrap();
    assert_eq!(run.finish(), None);
    assert_eq!(fs::read_dir(fx.records()).unwrap().count(), 0);
}

#[test]
fn a_nested_repository_made_during_the_run_is_left_whole_and_reported() {
    let fx = fixture();
    let run = fx.prepare("c1");
    fx.put("raw/nested/a.txt", "a");
    fx.git
        .run(&fx.vault.join("raw/nested"), &["init", "-q"])
        .unwrap();
    let changes = run.finish().expect("card");
    assert_eq!(
        changes.blocked,
        vec![Blocked::NewFolder {
            rel: "raw/nested/".into()
        }]
    );
    assert!(fx.exists("raw/nested/a.txt"));
}

#[cfg(unix)]
#[test]
fn writing_the_wiki_through_an_in_scope_link_is_reverted_as_a_wiki_change() {
    let fx = fixture();
    std::os::unix::fs::symlink(
        fx.vault.join("wiki/page.md"),
        fx.vault.join("private/link.md"),
    )
    .unwrap();
    let run = fx.prepare("c1");
    fs::write(fx.vault.join("private/link.md"), "# 링크로 고침\n").unwrap();
    let changes = run.finish().expect("card");
    assert_eq!(changes.files, vec![]);
    assert_eq!(changes.blocked, vec![denied("wiki/page.md")]);
    assert_eq!(fx.read("wiki/page.md"), "# 위키\n");
}

#[test]
fn paths_outside_the_vault_or_the_scope_trip_the_wire() {
    let fx = fixture();
    let mut run = fx.prepare("c1");
    let outside = format!("{}/../outside.md", fx.vault.display());
    run.saw("/etc/hosts");
    run.saw(&fx.vault.join("wiki/page.md").to_string_lossy());
    run.saw(&fx.vault.join("private/ok.md").to_string_lossy());
    run.saw(&outside);
    let changes = run.finish().expect("card");
    assert_eq!(
        changes.blocked,
        vec![
            Blocked::Outside {
                path: "/etc/hosts".into()
            },
            Blocked::DeniedTry {
                rel: "wiki/page.md".into()
            },
            Blocked::Outside { path: outside },
        ]
    );
}

#[test]
fn snapshots_keep_only_edited_untracked_notes() {
    let fx = fixture();
    fx.put("private/old.md", "# 옛 노트\n");
    let run = fx.prepare("c1");
    fx.put("private/2026-09-16.md", "# 어제 고침\n");
    let changes = run.finish().expect("card");
    let files = fx.records().join(&changes.id).join("files");
    assert!(files.join("private/2026-09-16.md").exists());
    assert!(!files.join("private/old.md").exists());
}

#[test]
fn a_human_edit_before_the_run_is_saved_first_and_not_counted_as_a_note_change() {
    let fx = fixture();
    fx.put("outputs/plan.md", "# 사람이 고친 계획\n");
    let run = fx.prepare("c1");
    assert!(
        fx.subjects()[0].starts_with("save: "),
        "{:?}",
        fx.subjects()
    );
    assert_eq!(run.finish(), None);
}

#[test]
fn a_busy_vault_reads_only_and_a_generic_folder_never_starts_a_run() {
    let fx = fixture();
    {
        let _wiki = fx.act.hold(&fx.vault, Holder::Other).unwrap();
        assert_eq!(
            fx.desk.prepare(&fx.vault, "c1").err(),
            Some(ReadonlyReason::WikiBusy)
        );
    }
    let first = fx.prepare("c1");
    assert_eq!(
        fx.desk.prepare(&fx.vault, "c2").err(),
        Some(ReadonlyReason::NoteBusy)
    );
    assert_eq!(first.finish(), None);
    let again = fx.prepare("c2");
    drop(again.finish());
    // 위키화의 잠금 파일이 있으면 위키화 중이다
    fs::create_dir_all(fx.vault.join(".locks")).unwrap();
    fs::write(fx.vault.join(".locks/vault-ingest.lock"), "").unwrap();
    assert_eq!(
        fx.desk.prepare(&fx.vault, "c1").err(),
        Some(ReadonlyReason::WikiBusy)
    );
    fs::remove_file(fx.vault.join(".locks/vault-ingest.lock")).unwrap();
    fx.git_run(&["checkout", "-q", "--detach"]);
    assert_eq!(
        fx.desk.prepare(&fx.vault, "c1").err(),
        Some(ReadonlyReason::Stuck)
    );

    let generic = tempfile::tempdir().unwrap();
    fs::write(generic.path().join("a.md"), "# a\n").unwrap();
    assert_eq!(
        fx.desk.prepare(generic.path(), "c1").err(),
        Some(ReadonlyReason::Generic)
    );
    assert_eq!(fs::read_dir(generic.path()).unwrap().count(), 1);
}

#[test]
fn while_waiting_for_approval_only_ignored_notes_are_written_and_nothing_is_committed() {
    let fx = fixture();
    fx.git_run(&["switch", "-q", "-c", "app/ingest-2026-09-17"]);
    fx.put("wiki/page.md", "# 사람이 고침\n");
    let run = fx.prepare("c1");
    assert!(run.ignored_only());
    fx.put("private/2026-09-17.md", "# 오늘\n");
    fx.put("outputs/plan.md", "# 계획 고침\n");
    fx.put("wiki/page.md", "# 엔진이 덮어씀\n");
    let changes = run.finish().expect("card");
    let rels: Vec<&str> = changes.files.iter().map(|f| f.rel.as_str()).collect();
    assert_eq!(rels, ["private/2026-09-17.md"]);
    assert_eq!(
        sorted(changes.blocked),
        sorted(vec![
            Blocked::Pending {
                rel: "outputs/plan.md".into()
            },
            denied("wiki/page.md")
        ])
    );
    assert_eq!(fx.read("outputs/plan.md"), "# 계획\n");
    // 실행 전 사람이 고친 내용으로 돌아간다 — 커밋된 내용이 아니다
    assert_eq!(fx.read("wiki/page.md"), "# 사람이 고침\n");
    assert_eq!(fx.subjects()[0], "seed");
}

fn undone(outcome: NoteUndoOutcome) -> ChangeSet {
    match outcome {
        NoteUndoOutcome::Done { changes } => changes,
        NoteUndoOutcome::Failed { reason } => panic!("undo failed: {reason:?}"),
    }
}

#[test]
fn undo_removes_created_tracked_notes_restores_edited_untracked_ones_and_runs_once() {
    let fx = fixture();
    let run = fx.prepare("c1");
    fx.put("outputs/new.md", "# 새 산출물\n");
    fx.put("private/2026-09-16.md", "# 어제 고침\n");
    let card = run.finish().expect("card");
    let changes = undone(fx.desk.undo(&fx.vault, &card.id, "c1"));
    assert_eq!(changes.undone, Some(true));
    assert!(
        changes
            .files
            .iter()
            .all(|f| f.state == Some(ChangeState::Undone))
    );
    assert!(!fx.exists("outputs/new.md"));
    assert_eq!(fx.read("private/2026-09-16.md"), "# 어제\n");
    assert!(
        fx.subjects()[0].starts_with("undo: "),
        "{:?}",
        fx.subjects()
    );
    let commits = fx.subjects().len();
    let again = undone(fx.desk.undo(&fx.vault, &card.id, "c1"));
    assert_eq!(again.undone, Some(true));
    assert_eq!(
        fx.subjects().len(),
        commits,
        "a second press makes no commit"
    );
    assert_eq!(fx.status(), "");
}

#[test]
fn undo_leaves_files_a_person_edited_after_the_answer() {
    let fx = fixture();
    let run = fx.prepare("c1");
    fx.put("outputs/plan.md", "# 계획\n\n- 엔진\n");
    fx.put("outputs/new.md", "# 새것\n");
    let card = run.finish().expect("card");
    fx.put("outputs/plan.md", "# 계획\n\n- 엔진\n- 사람\n");
    let changes = undone(fx.desk.undo(&fx.vault, &card.id, "c1"));
    assert_eq!(
        file(&changes, "outputs/plan.md").state,
        Some(ChangeState::Kept)
    );
    assert_eq!(
        file(&changes, "outputs/new.md").state,
        Some(ChangeState::Undone)
    );
    assert_eq!(fx.read("outputs/plan.md"), "# 계획\n\n- 엔진\n- 사람\n");
    assert!(!fx.exists("outputs/new.md"));
}

#[test]
fn undo_is_refused_for_another_conversation_a_busy_vault_pending_approval_and_odd_ids() {
    let fx = fixture();
    let run = fx.prepare("c1");
    fx.put("outputs/plan.md", "# 계획 고침\n");
    let card = run.finish().expect("card");
    let refused = |outcome| match outcome {
        NoteUndoOutcome::Failed { reason } => reason,
        NoteUndoOutcome::Done { changes } => panic!("undone: {changes:?}"),
    };
    assert_eq!(
        refused(fx.desk.undo(&fx.vault, &card.id, "c2")),
        NoteRefusal::Gone
    );
    {
        let _busy = fx.act.hold(&fx.vault, Holder::Other).unwrap();
        assert_eq!(
            refused(fx.desk.undo(&fx.vault, &card.id, "c1")),
            NoteRefusal::Busy
        );
    }
    fx.git_run(&["switch", "-q", "-c", "app/ingest-2026-09-17"]);
    assert_eq!(
        refused(fx.desk.undo(&fx.vault, &card.id, "c1")),
        NoteRefusal::Pending
    );
    fx.git_run(&["switch", "-q", "main"]);
    assert_eq!(
        refused(fx.desk.undo(&fx.vault, "../../etc/passwd", "c1")),
        NoteRefusal::Gone
    );
    assert_eq!(
        refused(
            fx.desk
                .undo(&fx.vault, "00000000-0000-4000-8000-000000000000", "c1")
        ),
        NoteRefusal::Gone
    );
    assert_eq!(fx.read("outputs/plan.md"), "# 계획 고침\n");
}

#[test]
fn records_older_than_thirty_days_are_removed_at_the_next_run() {
    let fx = fixture();
    let run = fx.prepare("c1");
    fx.put("outputs/plan.md", "# 계획 고침\n");
    let old = run.finish().expect("card");
    assert!(fx.desk.has(&fx.vault, &old.id));
    *fx.clock.lock().unwrap() = NOW + 31 * DAY;
    drop(fx.prepare("c1").finish());
    assert!(!fx.desk.has(&fx.vault, &old.id));
    let mut card = old.clone();
    mark_pruned(&mut card, |id| fx.desk.has(&fx.vault, id));
    assert_eq!(card.pruned, Some(true));
}

#[test]
fn a_run_cut_off_by_an_app_exit_is_finished_at_the_next_start_with_the_engines_evidence() {
    let fx = fixture();
    let mut run = fx.prepare("c1");
    fx.put("private/2026-09-17.md", "# 오늘\n");
    fx.put("wiki/by-shell.md", "# 셸로\n");
    run.used("Bash");
    // 이 프로세스에서 도는 실행은 복구가 건드리지 않는다
    assert!(fx.desk.recover(&fx.vault).is_empty());
    // 앱이 꺼졌다 — 판정 없이 실행이 사라진다
    drop(run);
    let desk = NoteDesk::new(
        NoteRuns::new(&fx.snapshots),
        Arc::clone(&fx.git),
        Arc::default(),
        Arc::new(Act::default()),
    );
    let cards = desk.recover(&fx.vault);
    assert_eq!(cards.len(), 1);
    let (conversation, changes) = &cards[0];
    assert_eq!(conversation, "c1");
    assert_eq!(changes.interrupted, Some(true));
    assert_eq!(
        file(changes, "private/2026-09-17.md").kind,
        ChangeKind::Created
    );
    assert_eq!(changes.blocked, vec![denied("wiki/by-shell.md")]);
    assert!(!fx.exists("wiki/by-shell.md"));
    assert!(desk.recover(&fx.vault).is_empty(), "finished once");
}

#[test]
fn a_run_cut_off_before_its_state_was_recorded_is_dropped_without_judging() {
    let fx = fixture();
    let run = fx.prepare("c1");
    let id = run.id().to_string();
    drop(run);
    let file = fx.records().join(&id).join("run.json");
    let mut record: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    record["captured"] = serde_json::json!(false);
    fs::write(&file, record.to_string()).unwrap();
    fx.put("private/2026-09-17.md", "# 오늘\n");
    assert!(fx.desk.recover(&fx.vault).is_empty());
    assert!(!fx.records().join(&id).exists());
    assert!(fx.exists("private/2026-09-17.md"));
}

fn ready(review: HunkReview) -> (Vec<doki_note::ChangeHunk>, String) {
    match review {
        HunkReview::Ready { hunks, hash } => (hunks, hash),
        HunkReview::Unavailable { reason } => panic!("unavailable: {reason:?}"),
    }
}

#[test]
fn two_apart_edits_split_into_two_hunks_and_undoing_one_keeps_the_other_with_an_undo_commit() {
    let fx = fixture();
    fx.put("outputs/plan.md", "# 계획\n\n하나\n둘\n셋\n넷\n다섯\n");
    fx.git_run(&["commit", "-qam", "plan"]);
    let run = fx.prepare("c1");
    fx.put(
        "outputs/plan.md",
        "# 계획\n\n하나 고침\n둘\n셋\n넷\n다섯\n여섯\n",
    );
    let card = run.finish().expect("card");
    let (hunks, hash) = ready(fx.desk.review(&fx.vault, &card.id, "c1", "outputs/plan.md"));
    assert_eq!(hunks.len(), 2);
    assert_eq!(
        (
            hunks[0].line,
            hunks[0].removed.clone(),
            hunks[0].added.clone()
        ),
        (3, vec!["하나".to_string()], vec!["하나 고침".to_string()])
    );
    assert_eq!(hunks[1].added, vec!["여섯".to_string()]);
    let commits = fx.subjects().len();
    let outcome = fx
        .desk
        .reject_hunk(&fx.vault, &card.id, "c1", "outputs/plan.md", 0, &hash);
    let HunkRejectOutcome::Done { changes, review } = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(
        fx.read("outputs/plan.md"),
        "# 계획\n\n하나\n둘\n셋\n넷\n다섯\n여섯\n"
    );
    assert_eq!(fx.subjects().len(), commits + 1);
    assert!(
        fx.subjects()[0].starts_with("undo: plan"),
        "{:?}",
        fx.subjects()
    );
    assert_eq!(fx.status(), "");
    assert_eq!(file(&changes, "outputs/plan.md").state, None);
    let (left, _) = ready(review);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].added, vec!["여섯".to_string()]);
}

#[test]
fn undoing_the_last_hunk_of_a_created_file_removes_it() {
    let fx = fixture();
    let run = fx.prepare("c1");
    fx.put("private/2026-09-17.md", "# 오늘\n");
    let card = run.finish().expect("card");
    let (hunks, hash) = ready(
        fx.desk
            .review(&fx.vault, &card.id, "c1", "private/2026-09-17.md"),
    );
    assert_eq!(hunks.len(), 1);
    let outcome = fx
        .desk
        .reject_hunk(&fx.vault, &card.id, "c1", "private/2026-09-17.md", 0, &hash);
    let HunkRejectOutcome::Done { changes, review } = outcome else {
        panic!("{outcome:?}");
    };
    assert!(!fx.exists("private/2026-09-17.md"));
    assert_eq!(changes.undone, Some(true));
    assert_eq!(
        review,
        HunkReview::Unavailable {
            reason: NoteRefusal::Done
        }
    );
}

#[test]
fn a_file_edited_after_the_answer_or_a_moved_hash_is_neither_split_nor_undone() {
    let fx = fixture();
    let run = fx.prepare("c1");
    fx.put("outputs/plan.md", "# 계획\n\n- 엔진\n");
    fx.put("outputs/other.md", "# 다른\n");
    let card = run.finish().expect("card");
    let (_, hash) = ready(
        fx.desk
            .review(&fx.vault, &card.id, "c1", "outputs/other.md"),
    );
    let moved = fx
        .desk
        .reject_hunk(&fx.vault, &card.id, "c1", "outputs/other.md", 0, "stale");
    assert_eq!(
        moved,
        HunkRejectOutcome::Failed {
            reason: NoteRefusal::Moved
        }
    );
    let out_of_range = fx
        .desk
        .reject_hunk(&fx.vault, &card.id, "c1", "outputs/other.md", 9, &hash);
    assert_eq!(
        out_of_range,
        HunkRejectOutcome::Failed {
            reason: NoteRefusal::Moved
        }
    );
    fx.put("outputs/plan.md", "# 계획\n\n- 엔진\n- 사람\n");
    assert_eq!(
        fx.desk.review(&fx.vault, &card.id, "c1", "outputs/plan.md"),
        HunkReview::Unavailable {
            reason: NoteRefusal::Edited
        }
    );
    assert_eq!(
        fx.desk.review(&fx.vault, &card.id, "c2", "outputs/plan.md"),
        HunkReview::Unavailable {
            reason: NoteRefusal::Gone
        }
    );
    assert_eq!(fx.read("outputs/other.md"), "# 다른\n");
}

/// 더한 줄 범위들과 지운 글(어느 줄 뒤)들
type Spans = (Vec<(u32, u32)>, Vec<(u32, String)>);

fn changes_of(result: DocChanges) -> Spans {
    match result {
        DocChanges::Ready { added, removed, .. } => (
            added.into_iter().map(|a| (a.from, a.to)).collect(),
            removed.into_iter().map(|r| (r.after, r.text)).collect(),
        ),
        DocChanges::Unavailable { reason } => panic!("unavailable: {reason:?}"),
    }
}

fn unavailable(result: DocChanges) -> ChangesUnavailable {
    match result {
        DocChanges::Unavailable { reason } => reason,
        ready => panic!("ready: {ready:?}"),
    }
}

#[test]
fn changes_since_an_answer_come_from_its_base_commit_or_its_copy() {
    let fx = fixture();
    let run = fx.prepare("c1");
    fx.put("outputs/plan.md", "# 계획\n\n- 할 일\n");
    fx.put("private/2026-09-16.md", "# 어제 고침\n");
    fx.put("private/2026-09-17.md", "# 오늘\n둘째 줄\n");
    let card = run.finish().expect("card");
    let since = ChangeSince::Change {
        id: card.id.clone(),
    };
    assert_eq!(
        changes_of(
            fx.desk
                .doc_changes(&fx.vault, "outputs/plan.md", &since, NOW)
        ),
        (vec![(2, 3)], vec![])
    );
    // 비추적 노트는 사본과 견준다 — 다르면 git 이 1 로 끝나지만 오류가 아니다
    assert_eq!(
        changes_of(
            fx.desk
                .doc_changes(&fx.vault, "private/2026-09-16.md", &since, NOW)
        ),
        (vec![(1, 1)], vec![(0, "# 어제".to_string())])
    );
    // 이번 답이 만든 파일은 전부 더한 줄이다
    assert_eq!(
        changes_of(
            fx.desk
                .doc_changes(&fx.vault, "private/2026-09-17.md", &since, NOW)
        ),
        (vec![(1, 2)], vec![])
    );
    let gone = ChangeSince::Change {
        id: "00000000-0000-4000-8000-000000000000".into(),
    };
    assert_eq!(
        unavailable(
            fx.desk
                .doc_changes(&fx.vault, "outputs/plan.md", &gone, NOW)
        ),
        ChangesUnavailable::Gone
    );
    // 망가진 기록은 "지워졌다" 가 아니라 읽지 못했다
    fs::write(fx.records().join(&card.id).join("run.json"), "{broken").unwrap();
    assert_eq!(
        unavailable(
            fx.desk
                .doc_changes(&fx.vault, "outputs/plan.md", &since, NOW)
        ),
        ChangesUnavailable::Failed
    );
    assert_eq!(
        unavailable(
            fx.desk
                .doc_changes(&fx.vault, "../outside.md", &ChangeSince::Today, NOW)
        ),
        ChangesUnavailable::NotFound
    );
    assert_eq!(
        unavailable(
            fx.desk
                .doc_changes(&fx.vault, "outputs/none.md", &ChangeSince::Today, NOW)
        ),
        ChangesUnavailable::NotFound
    );
}

#[test]
fn changes_since_today_compare_with_the_last_commit_before_this_morning_or_say_there_is_none() {
    let fx = fixture();
    let now = jiff::Timestamp::now().as_millisecond();
    // 모든 커밋이 오늘 것이다 — 오늘 아침 이전 기록이 없다
    assert_eq!(
        unavailable(
            fx.desk
                .doc_changes(&fx.vault, "outputs/plan.md", &ChangeSince::Today, now)
        ),
        ChangesUnavailable::NoBaseToday
    );
    assert_eq!(
        unavailable(fx.desk.doc_changes(
            &fx.vault,
            "private/2026-09-16.md",
            &ChangeSince::Yesterday,
            now
        )),
        ChangesUnavailable::NoBaseYesterday
    );
    // 내일 보면 오늘 커밋이 기준이다
    fx.put("outputs/plan.md", "# 계획\n둘\n");
    assert_eq!(
        changes_of(fx.desk.doc_changes(
            &fx.vault,
            "outputs/plan.md",
            &ChangeSince::Today,
            now + 2 * DAY
        )),
        (vec![(2, 2)], vec![])
    );
}
