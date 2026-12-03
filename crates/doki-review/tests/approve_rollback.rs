//! 승인 — 페이지별 확정·원복 후 병합, 직후 되돌리기(AC-19). Electron 판 `review-service.test.ts` 를 옮겼다.
//! 거절한 페이지는 병합에 섞이지 않고, 검증이 막으면 기본 브랜치는 그대로, 되돌리기는 병합 뒤 커밋이 있으면 거절한다.
//! ui-hangul-ignore: 테스트 픽스처 본문

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use doki_git::{Git, GitRuntime, host_target};
use doki_review::items::{NewItem, ReviewItemSource, ReviewItemStore, SweepPage};
use doki_review::{
    FinalizeOutcome, GitStep, PageStatus, ReviewFailure, ReviewPage, UndoOutcome, finalize,
    finalize_with, list_pages, undo_merge,
};
use doki_verify::VerifyOutcome;

const BRANCH: &str = "app/ingest-2026-09-14";
const TODAY: &str = "2026-09-14";
const RUN_LOG_PATH: &str = "outputs/runs/2026-09-14-ingest-tester.md";
const RUN_LOG: &str = "---\ntype: run-log\nkind: ingest\nrun_date: \"2026-09-14\"\nauthor: tester\nsummary: \"fake ingest\"\npr:\nprocessed: 1\nnew_notes: 2\nupdated_notes: 1\ntags: []\nsources: []\nnotes: []\n---\n\n# Ingest\n\n## Dropped / Issues\n\n없음\n";
const EXISTING_ORIGINAL: &str = "---\ntype: concept\n---\n\n# Existing\n\noriginal\n";

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../src-tauri/resources/git")
        .join(host_target());
    let empty = std::env::temp_dir().join("doki-review-empty.gitconfig");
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

#[derive(Default)]
struct Opts {
    no_run_log: bool,
    touch_raw: bool,
    rename_raw: bool,
    tracked_clipping: bool,
    stale_volume: bool,
}

struct Vault {
    _dir: tempfile::TempDir,
    path: PathBuf,
    git: Git,
    main_head: String,
}

impl Vault {
    /// main 에 기존 페이지·raw 원문을 두고, 에이전트가 작업 브랜치에 남기는 결과를 흉내 낸다:
    /// 새 페이지 alpha·beta, 기존 페이지 existing 수정, INDEX·토픽 링크, raw 추가, run-log
    fn ingested(opts: Opts) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = fs::canonicalize(dir.path()).unwrap().join("vault");
        fs::create_dir(&path).unwrap();
        let git = git();
        doki_vault::create_vault(&git, &path, &skeleton(), None).expect("create vault");
        let mut v = Self {
            _dir: dir,
            path,
            git,
            main_head: String::new(),
        };
        v.git(&["config", "user.name", "Test User"]);
        v.git(&["config", "user.email", "t@example.com"]);
        v.put("wiki/existing.md", EXISTING_ORIGINAL);
        v.put("raw/seed.md", "# seed\n");
        v.append("wiki/INDEX.md", &["- [[existing]] — existing"]);
        // 볼륨 줄을 VAULT_MEMORY 에 적어 두는 옛 보관함 — 값은 실행 기록에서 파생되니 손으로 적은 줄은 곧 어긋난다
        if opts.stale_volume {
            v.append(
                "wiki/VAULT_MEMORY.md",
                &["- Volume to date: 0 ingest runs / 0 clippings 처리 — wiki article 0개, topic 1개"],
            );
        }
        // 클리핑을 main 에 커밋해 두는 보관함 — 위키화가 Clippings/ → raw/ 로 옮기면 git 은 rename 으로 본다
        if opts.tracked_clipping {
            v.put("Clippings/tracked.md", "# tracked clip\n\n본문\n");
            v.git(&["add", "-f", "Clippings/tracked.md"]);
        }
        v.git(&["add", "-A"]);
        v.git(&["commit", "-q", "-m", "seed"]);
        v.main_head = v.git(&["rev-parse", "main"]);

        v.git(&["checkout", "-q", "-b", BRANCH]);
        v.put("raw/2026-09-14-note.md", "# clip\n");
        v.put("wiki/alpha.md", "---\ntype: concept\n---\n\n# Alpha\n");
        v.put("wiki/beta.md", "---\ntype: concept\n---\n\n# Beta\n");
        v.put(
            "wiki/existing.md",
            "---\ntype: concept\n---\n\n# Existing\n\nchanged\n",
        );
        v.append(
            "wiki/INDEX.md",
            &["- [[alpha|Alpha]] — a", "- [[beta]] — b"],
        );
        v.put(
            "wiki/topics/ai.md",
            "---\ntype: topic\nup:\n---\n\n# AI\n\n## Related Notes\n\n- [[wiki/alpha]]\n- [[beta|Beta]]\n- [[alphabet]]\n- [[existing]]\n",
        );
        v.append("wiki/TOPIC_MAP.md", &["- [[topics/ai]]"]);
        if !opts.no_run_log {
            v.put(RUN_LOG_PATH, RUN_LOG);
        }
        if opts.touch_raw {
            v.put("raw/seed.md", "# seed edited\n");
        }
        if opts.rename_raw {
            v.git(&["mv", "raw/seed.md", "wiki/seed.md"]);
        }
        if opts.tracked_clipping {
            v.git(&["mv", "Clippings/tracked.md", "raw/tracked.md"]);
        }
        v.git(&["add", "-A"]);
        v.git(&["commit", "-q", "-m", "ingest"]);
        v
    }

    fn put(&self, rel: &str, text: &str) {
        let full = self.path.join(rel);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, text).unwrap();
    }

    fn append(&self, rel: &str, lines: &[&str]) {
        let text = format!("{}{}\n", self.read(rel), lines.join("\n"));
        self.put(rel, &text);
    }

    fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.path.join(rel)).unwrap()
    }

    fn exists(&self, rel: &str) -> bool {
        self.path.join(rel).exists()
    }

    fn git(&self, args: &[&str]) -> String {
        self.git.run(&self.path, args).unwrap().trim().to_string()
    }

    fn branch(&self) -> String {
        self.git(&["branch", "--show-current"])
    }

    fn finalize(&self, rejected: &[&str]) -> FinalizeOutcome {
        let rejected: Vec<String> = rejected.iter().map(|s| (*s).to_string()).collect();
        finalize(&self.git, &self.path, &rejected, TODAY)
    }

    fn undo(&self, branch: &str) -> UndoOutcome {
        undo_merge(&self.git, &self.path, branch)
    }
}

fn merged(rejected: &[&str]) -> FinalizeOutcome {
    FinalizeOutcome::Merged {
        branch: BRANCH.into(),
        rejected: rejected.iter().map(|s| (*s).to_string()).collect(),
    }
}

fn page(path: &str, status: PageStatus) -> ReviewPage {
    ReviewPage {
        path: path.into(),
        slug: path
            .trim_start_matches("wiki/")
            .trim_end_matches(".md")
            .into(),
        status,
        edited: false,
    }
}

#[test]
fn the_listing_splits_wiki_pages_from_other_changes() {
    let v = Vault::ingested(Opts::default());
    let listing = list_pages(&v.git, &v.path).unwrap();
    assert_eq!(listing.branch, BRANCH);
    assert_eq!(listing.default_branch, "main");
    assert_eq!(
        listing.pages,
        vec![
            page("wiki/alpha.md", PageStatus::Added),
            page("wiki/beta.md", PageStatus::Added),
            page("wiki/existing.md", PageStatus::Modified),
        ]
    );
    let mut others: Vec<String> = listing.others.into_iter().map(|c| c.path).collect();
    others.sort();
    assert_eq!(
        others,
        vec![
            RUN_LOG_PATH,
            "raw/2026-09-14-note.md",
            "wiki/INDEX.md",
            "wiki/TOPIC_MAP.md",
            "wiki/topics/ai.md"
        ]
    );
}

#[test]
fn off_a_work_branch_there_is_nothing_to_approve() {
    let v = Vault::ingested(Opts::default());
    v.git(&["checkout", "-q", "main"]);
    assert_eq!(list_pages(&v.git, &v.path), Err(ReviewFailure::Idle));
    assert_eq!(
        v.finalize(&[]),
        FinalizeOutcome::Failed {
            reason: ReviewFailure::Idle
        }
    );
}

#[test]
fn rejecting_a_new_page_drops_it_and_its_links_and_merges_the_rest() {
    let v = Vault::ingested(Opts::default());
    assert_eq!(v.finalize(&["wiki/alpha.md"]), merged(&["alpha"]));

    assert_eq!(v.branch(), "main");
    assert_eq!(v.git(&["rev-list", "--merges", "--count", "main"]), "1");
    assert!(!v.exists("wiki/alpha.md"));
    assert!(v.exists("wiki/beta.md"));
    assert!(v.exists("raw/2026-09-14-note.md"));
    // 거절한 페이지는 main 의 어느 커밋에도 없다 — 작업 브랜치에서 지운 뒤 병합했다
    assert_eq!(v.git(&["ls-tree", "main", "--", "wiki/alpha.md"]), "");
    let index = v.read("wiki/INDEX.md");
    assert!(!index.contains("[[alpha"), "{index}");
    assert!(index.contains("- [[beta]] — b"));
    let topic = v.read("wiki/topics/ai.md");
    assert!(!topic.contains("[[wiki/alpha]]"));
    assert!(topic.contains("- [[beta|Beta]]"));
    assert!(
        topic.contains("- [[alphabet]]"),
        "a longer name is not the same page"
    );
    assert!(v.read("wiki/TOPIC_MAP.md").contains("- [[topics/ai]]"));
    let run_log = v.read(RUN_LOG_PATH);
    let dropped = run_log.find("## Dropped / Issues").unwrap();
    assert!(run_log[dropped..].contains("- 거절됨: alpha"), "{run_log}");
    assert_eq!(
        v.git(&["diff", "--name-status", "HEAD~1", "HEAD", "--", "raw"]),
        "A\traw/2026-09-14-note.md"
    );
}

/// 거절로 가리키는 페이지가 없어진 새 주제 페이지는 지운다 — 주제 목록의 링크 줄도. 원래 있던 주제는 둔다
#[test]
fn a_new_topic_left_empty_by_a_rejection_is_dropped_with_its_links() {
    let v = Vault::ingested(Opts::default());
    v.put(
        "wiki/topics/solo.md",
        "---\ntype: topic\nup:\n---\n\n# Solo\n\n## Related Notes\n\n- [[wiki/alpha|Alpha]]\n",
    );
    v.append("wiki/TOPIC_MAP.md", &["- [[wiki/topics/solo|Solo]]"]);
    v.append("wiki/INDEX.md", &["- [[wiki/topics/solo|Solo]]"]);
    v.git(&["add", "-A"]);
    v.git(&["commit", "-q", "-m", "topic"]);
    assert_eq!(v.finalize(&["wiki/alpha.md"]), merged(&["alpha"]));
    assert!(!v.exists("wiki/topics/solo.md"));
    assert!(!v.read("wiki/TOPIC_MAP.md").contains("solo"));
    assert!(!v.read("wiki/INDEX.md").contains("solo"));
    assert!(
        v.exists("wiki/topics/ai.md"),
        "a topic with other pages stays"
    );
    assert!(v.read("wiki/TOPIC_MAP.md").contains("- [[topics/ai]]"));
}

/// 링크 모양 — #제목·|별칭·표 안의 \\|·하위 폴더 경로·정규식 글자가 든 이름. 다른 이름은 남긴다
#[test]
fn rejecting_drops_every_link_shape_to_the_page_and_nothing_else() {
    let v = Vault::ingested(Opts::default());
    v.put("wiki/tools/c++.md", "---\ntype: concept\n---\n\n# C++\n");
    v.append(
        "wiki/INDEX.md",
        &[
            "- [[c++#Intro]] — heading",
            "| [[tools/c++\\|C plus]] | table |",
            "- [[wiki/tools/c++|full]]",
            "- [[c+]] — other",
            "- [[cxx]] — other",
        ],
    );
    v.git(&["add", "-A"]);
    v.git(&["commit", "-q", "-m", "more"]);
    assert_eq!(v.finalize(&["wiki/tools/c++.md"]), merged(&["c++"]));
    let index = v.read("wiki/INDEX.md");
    assert!(!index.contains("c++"), "{index}");
    assert!(index.contains("- [[c+]] — other"), "{index}");
    assert!(index.contains("- [[cxx]] — other"), "{index}");
    // 앱 커밋은 앱 이름으로 남는다(저장소 설정보다 앞선다)
    assert_eq!(
        v.git(&["log", "-1", "--format=%an <%ae>", "main"]),
        "Doki <vault@doki.local>"
    );
    assert_eq!(
        v.git(&["log", "-1", "--format=%an", "main^2"]),
        "Doki",
        "the rejection commit"
    );
}

#[test]
fn rejecting_a_modified_page_restores_main_and_keeps_its_old_links() {
    let v = Vault::ingested(Opts::default());
    assert_eq!(v.finalize(&["wiki/existing.md"]), merged(&["existing"]));
    assert_eq!(v.read("wiki/existing.md"), EXISTING_ORIGINAL);
    assert!(
        v.read("wiki/INDEX.md")
            .contains("- [[existing]] — existing")
    );
    assert!(!v.read("wiki/topics/ai.md").contains("[[existing]]"));
    assert!(v.read("wiki/topics/ai.md").contains("- [[beta|Beta]]"));
}

#[test]
fn edits_made_outside_the_app_while_waiting_are_merged_too() {
    let v = Vault::ingested(Opts::default());
    v.append("wiki/INDEX.md", &["- 밖에서 고친 줄"]);
    assert_eq!(v.finalize(&[]), merged(&[]));
    assert_eq!(v.branch(), "main");
    assert!(v.read("wiki/INDEX.md").contains("- 밖에서 고친 줄"));
    assert_eq!(
        v.git(&["status", "--porcelain", "--untracked-files=no"]),
        ""
    );
}

#[test]
fn an_original_edited_outside_the_app_blocks_the_merge() {
    let v = Vault::ingested(Opts::default());
    v.put("raw/seed.md", "# seed 밖에서 고침\n");
    let outcome = v.finalize(&[]);
    assert!(
        matches!(outcome, FinalizeOutcome::VerifyFailed { .. }),
        "{outcome:?}"
    );
    assert_eq!(v.branch(), BRANCH);
    assert_eq!(v.git(&["rev-parse", "main"]), v.main_head);
}

#[test]
fn a_failed_verify_leaves_main_alone_and_returns_the_defects() {
    let v = Vault::ingested(Opts {
        no_run_log: true,
        ..Opts::default()
    });
    let FinalizeOutcome::VerifyFailed { defects } = v.finalize(&[]) else {
        panic!("expected verify-failed");
    };
    assert!(defects.iter().any(|d| d.contains("run-log")), "{defects:?}");
    assert_eq!(v.git(&["rev-parse", "main"]), v.main_head);
    assert_eq!(v.branch(), BRANCH);
}

#[test]
fn after_fixing_a_verify_failure_the_same_choice_merges() {
    let v = Vault::ingested(Opts {
        no_run_log: true,
        ..Opts::default()
    });
    assert!(matches!(
        v.finalize(&["wiki/alpha.md"]),
        FinalizeOutcome::VerifyFailed { .. }
    ));
    v.put(RUN_LOG_PATH, RUN_LOG);
    v.git(&["add", "-A"]);
    v.git(&["commit", "-q", "-m", "add run-log"]);
    // alpha 는 지난 시도의 정리 커밋으로 이미 빠졌다 — 같은 선택을 다시 보내도 모르는 경로가 아니다
    assert_eq!(v.finalize(&["wiki/alpha.md"]), merged(&[]));
    assert!(!v.exists("wiki/alpha.md"));
    assert_eq!(v.branch(), "main");
}

#[test]
fn moving_an_original_out_of_raw_stops_before_any_cleanup() {
    let v = Vault::ingested(Opts {
        rename_raw: true,
        ..Opts::default()
    });
    let head = v.git(&["rev-parse", "HEAD"]);
    let FinalizeOutcome::Failed {
        reason: ReviewFailure::RawChanged { changes },
    } = v.finalize(&[])
    else {
        panic!("expected raw-changed");
    };
    assert!(
        changes.iter().any(|c| c.contains("raw/seed.md")),
        "{changes:?}"
    );
    assert_eq!(v.git(&["rev-parse", "HEAD"]), head);
    assert_eq!(v.git(&["rev-parse", "main"]), v.main_head);
}

#[test]
fn a_tracked_clipping_moved_into_raw_counts_as_an_addition() {
    let v = Vault::ingested(Opts {
        tracked_clipping: true,
        ..Opts::default()
    });
    assert_eq!(v.finalize(&["wiki/alpha.md"]), merged(&["alpha"]));
    assert_eq!(v.branch(), "main");
    assert!(v.exists("raw/tracked.md"));
    assert!(!v.exists("Clippings/tracked.md"));
}

#[test]
fn a_stale_volume_line_is_recomputed_before_verify() {
    let v = Vault::ingested(Opts {
        stale_volume: true,
        ..Opts::default()
    });
    assert_eq!(v.finalize(&["wiki/alpha.md"]), merged(&["alpha"]));
    let memory = v.read("wiki/VAULT_MEMORY.md");
    let volume = memory
        .lines()
        .find(|l| l.starts_with("- Volume to date:"))
        .unwrap();
    // alpha 를 거절해 beta·existing 두 노트가 남는다
    assert!(
        volume.starts_with("- Volume to date: 1 ingest runs / "),
        "{volume}"
    );
    assert!(volume.contains("wiki 2 notes"), "{volume}");
}

#[test]
fn when_verify_cannot_run_nothing_merges() {
    let v = Vault::ingested(Opts::default());
    let outcome = finalize_with(&v.git, &v.path, &[], TODAY, |_, _, _| {
        VerifyOutcome::Unavailable {
            expected: vec!["wiki".into()],
        }
    });
    assert_eq!(
        outcome,
        FinalizeOutcome::Failed {
            reason: ReviewFailure::VerifyUnavailable {
                expected: vec!["wiki".into()]
            }
        }
    );
    assert_eq!(v.git(&["rev-parse", "main"]), v.main_head);
}

#[test]
fn an_edited_original_stops_before_rejecting_anything() {
    let v = Vault::ingested(Opts {
        touch_raw: true,
        ..Opts::default()
    });
    let head = v.git(&["rev-parse", "HEAD"]);
    assert_eq!(
        v.finalize(&["wiki/alpha.md"]),
        FinalizeOutcome::Failed {
            reason: ReviewFailure::RawChanged {
                changes: vec!["M raw/seed.md".into()]
            }
        }
    );
    assert_eq!(v.git(&["rev-parse", "HEAD"]), head);
    assert_eq!(v.git(&["rev-parse", "main"]), v.main_head);
    assert!(v.exists("wiki/alpha.md"));
}

/// 승인을 기다리는 사이 앱에서 고친 페이지(`edit:`)·저장 안 한 변경을 거절하면 고친 것까지 사라진다 — 막고 아무것도 바꾸지 않는다
#[test]
fn a_page_edited_by_hand_while_waiting_is_not_rejected() {
    let v = Vault::ingested(Opts::default());
    v.append("wiki/alpha.md", &["", "내가 더한 줄"]);
    v.git(&["add", "wiki/alpha.md"]);
    v.git(&["commit", "-q", "-m", "edit: alpha"]);
    v.append("wiki/existing.md", &["", "저장 안 한 줄"]);
    let head = v.git(&["rev-parse", "HEAD"]);
    // 목록이 먼저 표시한다 — 화면이 그 행의 거절을 잠근다
    let edited: Vec<String> = list_pages(&v.git, &v.path)
        .unwrap()
        .pages
        .into_iter()
        .filter(|p| p.edited)
        .map(|p| p.slug)
        .collect();
    assert_eq!(edited, ["alpha", "existing"]);
    assert_eq!(
        v.finalize(&["wiki/alpha.md", "wiki/beta.md", "wiki/existing.md"]),
        FinalizeOutcome::Failed {
            reason: ReviewFailure::EditedReject {
                pages: vec!["alpha".into(), "existing".into()]
            }
        }
    );
    assert_eq!(v.git(&["rev-parse", "HEAD"]), head);
    assert!(v.read("wiki/alpha.md").contains("내가 더한 줄"));
    assert!(v.read("wiki/existing.md").contains("저장 안 한 줄"));
    // 고친 페이지를 넣기로 두면 나머지 거절은 그대로 된다
    assert_eq!(v.finalize(&["wiki/beta.md"]), merged(&["beta"]));
    assert!(v.read("wiki/alpha.md").contains("내가 더한 줄"));
}

#[test]
fn rejecting_a_path_not_in_the_listing_changes_nothing() {
    let v = Vault::ingested(Opts::default());
    let head = v.git(&["rev-parse", "HEAD"]);
    assert_eq!(
        v.finalize(&["raw/2026-09-14-note.md"]),
        FinalizeOutcome::Failed {
            reason: ReviewFailure::UnknownReject {
                paths: vec!["raw/2026-09-14-note.md".into()]
            }
        }
    );
    assert_eq!(v.git(&["rev-parse", "HEAD"]), head);
}

/// 승인을 기다리는 사이 기본 브랜치가 같은 줄을 다르게 고쳤다(팀 받기 등) — 병합이 충돌해도 반쯤 병합된 채 남지 않는다
#[test]
fn a_conflicting_merge_leaves_main_untouched_and_the_draft_waiting() {
    let v = Vault::ingested(Opts::default());
    let head = v.git(&["rev-parse", "HEAD"]);
    v.git(&["checkout", "-q", "main"]);
    v.put(
        "wiki/existing.md",
        "---\ntype: concept\n---\n\n# Existing\n\nteam\n",
    );
    v.git(&["commit", "-q", "-am", "edit: existing"]);
    let main = v.git(&["rev-parse", "main"]);
    v.git(&["checkout", "-q", BRANCH]);

    let outcome = v.finalize(&[]);
    assert!(
        matches!(
            outcome,
            FinalizeOutcome::Failed {
                reason: ReviewFailure::Git {
                    step: GitStep::Apply,
                    ..
                }
            }
        ),
        "{outcome:?}"
    );
    assert_eq!(v.git(&["rev-parse", "main"]), main);
    assert_eq!(v.branch(), BRANCH);
    assert!(!v.path.join(".git/MERGE_HEAD").exists());
    assert_eq!(
        v.git(&["status", "--porcelain", "--untracked-files=no"]),
        ""
    );
    assert!(v.read("wiki/existing.md").contains("changed"));
    // 정리 커밋 없이 실패했으니 작업 브랜치 머리도 그대로다(볼륨 줄이 없는 보관함)
    assert_eq!(v.git(&["rev-parse", "HEAD"]), head);
}

#[test]
fn undo_puts_main_back_and_reopens_the_draft_with_its_rejections() {
    let v = Vault::ingested(Opts::default());
    assert_eq!(v.finalize(&["wiki/alpha.md"]), merged(&["alpha"]));

    assert_eq!(
        v.undo(BRANCH),
        UndoOutcome::Undone {
            branch: BRANCH.into()
        }
    );
    assert_eq!(v.git(&["rev-parse", "main"]), v.main_head);
    assert_eq!(v.branch(), BRANCH);
    let listing = list_pages(&v.git, &v.path).unwrap();
    assert_eq!(
        listing
            .pages
            .iter()
            .map(|p| p.path.as_str())
            .collect::<Vec<_>>(),
        vec!["wiki/beta.md", "wiki/existing.md"]
    );
    assert_eq!(v.finalize(&[]), merged(&[]));
    assert_eq!(v.git(&["rev-list", "--merges", "--count", "main"]), "1");
}

#[test]
fn undo_refuses_after_main_moved_on() {
    let v = Vault::ingested(Opts::default());
    assert_eq!(v.finalize(&[]), merged(&[]));
    v.put(
        "wiki/beta.md",
        "---\ntype: concept\n---\n\n# Beta\n\nedited\n",
    );
    v.git(&["commit", "-q", "-am", "edit: beta"]);
    let head = v.git(&["rev-parse", "main"]);
    assert_eq!(
        v.undo(BRANCH),
        UndoOutcome::Failed {
            reason: ReviewFailure::UndoMoved
        }
    );
    assert_eq!(v.git(&["rev-parse", "main"]), head);
    assert_eq!(v.branch(), "main");
}

#[test]
fn undo_refuses_once_the_team_copy_holds_the_merge() {
    for remote_ahead in [false, true] {
        let v = Vault::ingested(Opts::default());
        assert_eq!(v.finalize(&[]), merged(&[]));
        let head = v.git(&["rev-parse", "main"]);
        // 올린 뒤 받아 온 원격 기록 — 동료가 그 위에 한 건 더 올렸을 수도 있다
        let remote = if remote_ahead {
            v.git(&["commit-tree", "HEAD^{tree}", "-p", "HEAD", "-m", "mate"])
        } else {
            head.clone()
        };
        v.git(&["update-ref", "refs/remotes/origin/main", &remote]);
        assert_eq!(
            v.undo(BRANCH),
            UndoOutcome::Failed {
                reason: ReviewFailure::UndoPushed
            },
            "remote_ahead={remote_ahead}"
        );
        assert_eq!(v.git(&["rev-parse", "main"]), head);
    }
}

#[test]
fn undo_goes_ahead_when_the_team_copy_is_behind_the_merge() {
    let v = Vault::ingested(Opts::default());
    v.git(&["update-ref", "refs/remotes/origin/main", &v.main_head]);
    assert_eq!(v.finalize(&[]), merged(&[]));
    assert!(matches!(v.undo(BRANCH), UndoOutcome::Undone { .. }));
    assert_eq!(v.git(&["rev-parse", "main"]), v.main_head);
}

#[test]
fn undo_refuses_unsaved_changes_or_a_foreign_branch_name() {
    let v = Vault::ingested(Opts::default());
    assert_eq!(v.finalize(&[]), merged(&[]));
    let head = v.git(&["rev-parse", "main"]);
    assert_eq!(
        v.undo("feature/x"),
        UndoOutcome::Failed {
            reason: ReviewFailure::NotDraft
        }
    );
    v.put("wiki/beta.md", "dirty\n");
    assert_eq!(
        v.undo(BRANCH),
        UndoOutcome::Failed {
            reason: ReviewFailure::UnsavedVault
        }
    );
    assert_eq!(v.git(&["rev-parse", "main"]), head);
    assert_eq!(v.read("wiki/beta.md"), "dirty\n");
}

#[test]
fn undo_off_the_default_branch_or_for_a_deleted_branch_says_why() {
    let v = Vault::ingested(Opts::default());
    assert_eq!(
        v.undo(BRANCH),
        UndoOutcome::Failed {
            reason: ReviewFailure::NoDraftToUndo
        }
    );
    assert_eq!(v.finalize(&[]), merged(&[]));
    v.git(&["branch", "-D", BRANCH]);
    assert!(matches!(
        v.undo(BRANCH),
        UndoOutcome::Failed {
            reason: ReviewFailure::Git {
                step: GitStep::Unapply,
                ..
            }
        }
    ));
}

fn missing(title: &str) -> NewItem {
    NewItem {
        source: ReviewItemSource::AiLint,
        kind: "missing-page".into(),
        title: title.into(),
        detail: String::new(),
        rel: None,
    }
}

#[test]
fn review_items_keep_dismissals_and_follow_finalize() {
    let data = tempfile::tempdir().unwrap();
    let vault = tempfile::tempdir().unwrap();
    let store = ReviewItemStore::new(data.path());
    let no_pages = || Ok(Vec::new());
    let defects = vec![
        "wiki/beta.md:3 frontmatter is not closed".to_string(),
        "raw/wiki/x.md changed (append-only violation)".to_string(),
    ];
    store.record_finalize(
        vault.path(),
        &FinalizeOutcome::VerifyFailed {
            defects: defects.clone(),
        },
    );
    let items = store.list(vault.path(), no_pages);
    assert_eq!(
        items
            .iter()
            .map(|i| (i.title.as_str(), i.rel.as_deref()))
            .collect::<Vec<_>>(),
        vec![
            (defects[0].as_str(), Some("wiki/beta.md")),
            (defects[1].as_str(), None)
        ]
    );
    // 같은 결함이 다시 들어와도 한 번만, 무시는 유지된다
    assert!(store.dismiss(vault.path(), &items[0].id).unwrap());
    assert!(!store.dismiss(vault.path(), &items[0].id).unwrap());
    store.add_verify_defects(vault.path(), &defects).unwrap();
    assert_eq!(store.list(vault.path(), no_pages).len(), 1);
    assert_eq!(store.list_dismissed(vault.path(), no_pages).len(), 1);
    assert!(store.restore(vault.path(), &items[0].id).unwrap());
    assert_eq!(store.list(vault.path(), no_pages).len(), 2);

    // 다른 출처 항목은 병합이 지우지 않는다
    store.add(vault.path(), vec![missing("Gamma")]).unwrap();
    store.record_finalize(vault.path(), &merged(&[]));
    let left = store.list(vault.path(), no_pages);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].title, "Gamma");
    assert_eq!(left[0].id.len(), 16);
}

/// 옛 판이 쓴 id 와 같아야 무시 상태가 이어진다 — node 로 sha256(['verify','defect','wiki/a.md','wiki/a.md:1 x'].join('\\0')) 앞 16자
#[test]
fn review_item_ids_match_the_electron_hash() {
    let data = tempfile::tempdir().unwrap();
    let vault = tempfile::tempdir().unwrap();
    let store = ReviewItemStore::new(data.path());
    store
        .add_verify_defects(vault.path(), &["wiki/a.md:1 x".to_string()])
        .unwrap();
    let items = store.list(vault.path(), || Ok(Vec::new()));
    assert_eq!(items[0].id, "46677a4e5f66de1a");
    assert_eq!(items[0].rel.as_deref(), Some("wiki/a.md"));
}

#[test]
fn missing_page_items_disappear_once_the_page_exists() {
    let data = tempfile::tempdir().unwrap();
    let vault = tempfile::tempdir().unwrap();
    let store = ReviewItemStore::new(data.path());
    store
        .add(
            vault.path(),
            vec![
                missing("Deep Work"),
                missing("herdr"),
                missing("TCP/IP"),
                missing("Later"),
            ],
        )
        .unwrap();
    let pages = || {
        Ok(vec![
            SweepPage {
                rel: "wiki/deep.md".into(),
                slug: "deep".into(),
                title: "deep  work".into(),
            },
            SweepPage {
                rel: "wiki/tools/herdr.md".into(),
                slug: "tools/herdr".into(),
                title: "Herdr 소개".into(),
            },
            SweepPage {
                rel: "wiki/ip.md".into(),
                slug: "ip".into(),
                title: "Internet Protocol".into(),
            },
        ])
    };
    let titles: Vec<String> = store
        .list(vault.path(), pages)
        .into_iter()
        .map(|i| i.title)
        .collect();
    // 제목(공백·대소문자 무시)이나 링크로 풀리면 지운다. '/' 가 든 이름은 제목으로만 본다
    assert_eq!(titles, vec!["TCP/IP", "Later"]);
    // 지운 항목은 페이지 목록 없이도 돌아오지 않는다
    assert_eq!(store.list(vault.path(), || Ok(Vec::new())).len(), 2);
}

#[test]
fn a_broken_review_items_file_reads_as_empty() {
    let data = tempfile::tempdir().unwrap();
    let vault = tempfile::tempdir().unwrap();
    let store = ReviewItemStore::new(data.path());
    store.add(vault.path(), vec![missing("A")]).unwrap();
    let dir = data.path().join("review-items");
    let file = fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
    fs::write(&file, "{not json").unwrap();
    assert!(store.list(vault.path(), || Ok(Vec::new())).is_empty());
    let _ = Path::new(&file);
}
