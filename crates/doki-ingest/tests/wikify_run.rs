//! 위키화 한 번 — 가짜 초안 실행기로 준비·초안·조립·계약 확인을 돌린다(AC-18). 기본 브랜치는 건드리지 않고
//! 작업 브랜치에 커밋까지만, 실행 전 편집은 따로 저장, 같은 날 두 번째 실행은 `-2`, 계약이 깨지면 실패.
//! ui-hangul-ignore: 테스트 픽스처 본문

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use doki_engine::{EngineEvent, Phase, PhaseProgress, SourceState};
use doki_git::{Git, GitRuntime, host_target};
use doki_ingest::pipeline::{BoxFuture, DraftRunner, Emit, IngestHooks, run_pipeline};
use doki_ingest::prepare::PreparedClipping;
use doki_ingest::queue::QueueStatus;
use doki_ingest::{IngestFailure, IngestOutcome};

const DATE: &str = "2026-11-30";

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../src-tauri/resources/git")
        .join(host_target());
    let empty = std::env::temp_dir().join("doki-ingest-empty.gitconfig");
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

const INDEX: &str =
    "# Index\n\n## Articles\n\n_No compiled wiki articles yet._\n\n## Topics\n\n_No topics yet._\n";
const TOPIC_MAP: &str = "# Topic Map\n\n## Root Topics\n\n_No topics yet._\n";

struct Vault {
    _dir: tempfile::TempDir,
    path: PathBuf,
    git: Git,
}

impl Vault {
    fn new(extra: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = fs::canonicalize(dir.path()).unwrap();
        let mut files: Vec<(&str, &str)> = vec![
            ("Clippings/.gitkeep", ""),
            ("raw/.gitkeep", ""),
            ("outputs/runs/.gitkeep", ""),
            ("wiki/INDEX.md", INDEX),
            ("wiki/TOPIC_MAP.md", TOPIC_MAP),
            ("wiki/topics/.gitkeep", ""),
        ];
        files.extend_from_slice(extra);
        for (rel, text) in files {
            let full = path.join(rel);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, text).unwrap();
        }
        let git = git();
        for args in [
            vec!["init", "-q", "-b", "main"],
            vec!["config", "user.name", "Test User"],
            vec!["config", "user.email", "t@example.com"],
            vec!["add", "-A"],
            vec!["commit", "-q", "-m", "init"],
        ] {
            git.run(&path, &args).unwrap();
        }
        Self {
            _dir: dir,
            path,
            git,
        }
    }

    fn put(&self, rel: &str, text: &str) {
        let full = self.path.join(rel);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, text).unwrap();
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

    fn subjects(&self, range: &str) -> Vec<String> {
        self.git(&["log", "--format=%s", range])
            .lines()
            .map(str::to_string)
            .collect()
    }

    async fn run(
        &self,
        runner: &Fake,
    ) -> (IngestOutcome, Vec<EngineEvent>, Vec<(String, QueueStatus)>) {
        let mut events = Vec::new();
        let mut hooks = Marks::default();
        let outcome = run_pipeline(
            &self.git,
            &self.path,
            DATE,
            runner,
            &mut |e| events.push(e),
            &mut hooks,
        )
        .await;
        (outcome, events, hooks.marks)
    }
}

#[derive(Default)]
struct Marks {
    marks: Vec<(String, QueueStatus)>,
}

impl IngestHooks for Marks {
    fn on_prepared(&mut self, clippings: &[PreparedClipping]) {
        for c in clippings {
            self.marks
                .push((c.clipping_name.clone(), QueueStatus::Pending));
        }
    }
    fn mark(&mut self, name: &str, status: QueueStatus) {
        self.marks.push((name.to_string(), status));
    }
}

type Act = Box<dyn Fn(&Path) + Send + Sync>;

/// 가짜 초안 실행기 — 답을 차례로 내고 받은 프롬프트를 남긴다
#[derive(Default)]
struct Fake {
    replies: Mutex<VecDeque<Reply>>,
    prompts: Mutex<Vec<String>>,
    canceled: AtomicBool,
    vault: PathBuf,
}

enum Reply {
    Text(String),
    Fail,
    Cancel,
    /// 답하기 전에 보관함에 무언가 한다(에이전트가 규칙을 어기는 경우)
    Act(Act, String),
}

impl Fake {
    fn new(vault: &Path, replies: Vec<Reply>) -> Self {
        Self {
            replies: Mutex::new(replies.into()),
            vault: vault.to_path_buf(),
            ..Self::default()
        }
    }
    fn prompts(&self) -> Vec<String> {
        self.prompts.lock().unwrap().clone()
    }
}

impl DraftRunner for Fake {
    fn run<'a>(&'a self, prompt: &'a str, emit: &'a mut Emit<'_>) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            self.prompts.lock().unwrap().push(prompt.to_string());
            let reply = self.replies.lock().unwrap().pop_front();
            match reply {
                Some(Reply::Text(text)) => {
                    emit(EngineEvent::Text { text });
                    emit(EngineEvent::Done {
                        ok: true,
                        canceled: false,
                    });
                }
                Some(Reply::Act(act, text)) => {
                    act(&self.vault);
                    emit(EngineEvent::Text { text });
                    emit(EngineEvent::Done {
                        ok: true,
                        canceled: false,
                    });
                }
                Some(Reply::Cancel) => {
                    self.canceled.store(true, Ordering::SeqCst);
                    emit(EngineEvent::Done {
                        ok: false,
                        canceled: true,
                    });
                }
                Some(Reply::Fail) | None => emit(EngineEvent::Done {
                    ok: false,
                    canceled: false,
                }),
            }
        })
    }
    fn is_canceled(&self) -> bool {
        self.canceled.load(Ordering::SeqCst)
    }
}

fn page(slug: &str, title: &str, topic: &str) -> String {
    format!(
        "@@ wiki/{slug}.md\n---\ntype: concept\ntopics: [{topic}]\nstatus: stub\n---\n# {title}\n\n## Summary\n\n{title} 요약.\n"
    )
}

fn clipping(title: &str, source: &str, body: &str) -> String {
    format!("---\ntitle: {title}\nsource: {source}\n---\n{body}\n")
}

const SUCCEEDED: fn(&str) -> IngestOutcome = |branch| IngestOutcome::Succeeded {
    branch: branch.into(),
};

/// doki 템플릿 보관함 — 실행 기록이 `outputs/README.md` 의 Document Map 에 걸려야 템플릿 검증(도달성)을 넘는다
#[tokio::test]
async fn a_template_vault_links_the_run_log_from_the_outputs_hub() {
    let v = Vault::new(&[
        (
            "outputs/README.md",
            "# outputs/\n\n## Document Map\n\n- [Ingest 2026-10-19](runs/2026-10-19-ingest-steve-lemon.md)\n",
        ),
        (
            "Clippings/memo.md",
            &clipping("메모", "memo.hwp", "회의 메모."),
        ),
    ]);
    let runner = Fake::new(&v.path, vec![Reply::Text(page("memo", "메모", "notes"))]);
    let (outcome, _, _) = v.run(&runner).await;
    assert_eq!(outcome, SUCCEEDED("app/ingest-2026-11-30"));
    assert_eq!(
        v.read("outputs/README.md"),
        "# outputs/\n\n## Document Map\n\n- [Ingest 2026-10-19](runs/2026-10-19-ingest-steve-lemon.md)\n- [Ingest 2026-11-30](runs/2026-11-30-ingest-test-user.md)\n"
    );
    // 허브 줄도 위키화 커밋에 든다 — 승인 전 기본 줄기를 건드리지 않는다
    assert_eq!(v.git(&["status", "--porcelain"]), "");
}

/// doki 템플릿 색인 — `[[wiki/topics/x|Title]]` 로 이미 있는 토픽은 다시 달지 않고, 절 사이 빈 줄을 남긴다
#[tokio::test]
async fn a_template_index_keeps_its_topics_and_blank_lines() {
    let v = Vault::new(&[
        (
            "wiki/INDEX.md",
            "# Wiki Index\n\n## Topics\n\n- [[wiki/topics/agents|Agents]]\n\n## Articles\n\n- [[wiki/old|Old]]\n\n## Vault Hubs\n\n- [[projects/README|Projects]]\n",
        ),
        (
            "wiki/TOPIC_MAP.md",
            "# Topic Map\n\n## Root Topics\n\n- [[wiki/topics/agents|Agents]]\n\n## Maintenance\n\n- keep\n",
        ),
        (
            "wiki/topics/agents.md",
            "---\ntype: topic\nup:\n---\n\n# Agents\n\n## Related Notes\n\n-\n",
        ),
        (
            "Clippings/memo.md",
            &clipping("메모", "memo.hwp", "회의 메모."),
        ),
    ]);
    let runner = Fake::new(&v.path, vec![Reply::Text(page("memo", "메모", "agents"))]);
    let (outcome, _, _) = v.run(&runner).await;
    assert_eq!(outcome, SUCCEEDED("app/ingest-2026-11-30"));
    assert_eq!(
        v.read("wiki/INDEX.md"),
        "# Wiki Index\n\n## Topics\n\n- [[wiki/topics/agents|Agents]]\n\n## Articles\n\n- [[wiki/old|Old]]\n- [[wiki/memo|메모]]\n\n## Vault Hubs\n\n- [[projects/README|Projects]]\n"
    );
    assert_eq!(
        v.read("wiki/TOPIC_MAP.md"),
        "# Topic Map\n\n## Root Topics\n\n- [[wiki/topics/agents|Agents]]\n\n## Maintenance\n\n- keep\n"
    );
    assert!(
        v.read("wiki/topics/agents.md")
            .ends_with("## Related Notes\n\n- [[wiki/memo|메모]]\n")
    );
}

// 옛 판은 본문 목록에 `- "[[…]]"` 를 썼다 — 화면에 따옴표째 보이고, 새 판 줄과 같은 주제가 두 번 나왔다
#[tokio::test]
async fn old_quoted_index_lines_are_unquoted_and_deduplicated() {
    let v = Vault::new(&[
        (
            "wiki/INDEX.md",
            "# Wiki Index\n\n## Topics\n\n- \"[[topics/agents|agents]]\"\n- [[wiki/topics/agents|Agents]]\n\n## Articles\n\n- \"[[old|옛 글]]\"\n\n## Vault Hubs\n\n- [[projects/README|Projects]]\n",
        ),
        (
            "Clippings/memo.md",
            &clipping("메모", "memo.hwp", "회의 메모."),
        ),
    ]);
    let runner = Fake::new(&v.path, vec![Reply::Text(page("memo", "메모", "agents"))]);
    let (outcome, _, _) = v.run(&runner).await;
    assert_eq!(outcome, SUCCEEDED("app/ingest-2026-11-30"));
    assert_eq!(
        v.read("wiki/INDEX.md"),
        "# Wiki Index\n\n## Topics\n\n- [[topics/agents|agents]]\n\n## Articles\n\n- [[old|옛 글]]\n- [[wiki/memo|메모]]\n\n## Vault Hubs\n\n- [[projects/README|Projects]]\n"
    );
}

// 링크 없는 새 페이지는 점검의 "다른 곳으로 안 이어지는 페이지" 가 된다 — 주제 페이지로 길을 낸다.
// 이미 링크가 있는 페이지는 건드리지 않는다
#[tokio::test]
async fn a_page_without_links_gets_its_topic_under_connections() {
    let v = Vault::new(&[
        (
            "Clippings/memo.md",
            &clipping("메모", "memo.hwp", "회의 메모."),
        ),
        (
            "Clippings/plan.md",
            &clipping("계획", "plan.hwp", "계획 메모."),
        ),
    ]);
    let linked = "@@ wiki/plan.md\n---\ntype: concept\ntopics: [agents]\nstatus: stub\n---\n# 계획\n\n## Summary\n\n[[memo|메모]] 를 보고 세운 계획.\n";
    let runner = Fake::new(
        &v.path,
        vec![
            Reply::Text(page("memo", "메모", "agents")),
            Reply::Text(linked.to_string()),
        ],
    );
    let (outcome, _, _) = v.run(&runner).await;
    assert_eq!(outcome, SUCCEEDED("app/ingest-2026-11-30"));
    let memo = v.read("wiki/memo.md");
    assert!(
        memo.ends_with("## Connections\n\n- [[wiki/topics/agents|Agents]]\n"),
        "{memo}"
    );
    let plan = v.read("wiki/plan.md");
    assert!(plan.contains("[[memo|메모]]"), "{plan}");
    assert!(!plan.contains("## Connections"));
}

#[tokio::test]
async fn one_clipping_becomes_a_page_on_a_work_branch_and_main_is_untouched() {
    let v = Vault::new(&[(
        "Clippings/Agent Memory!.md",
        &clipping("에이전트 기억", "https://ex.com/a", "기억에 관한 글."),
    )]);
    let main_before = v.git(&["rev-parse", "main"]);
    let runner = Fake::new(
        &v.path,
        vec![Reply::Text(page("agent-memory", "에이전트 기억", "agents"))],
    );
    let (outcome, events, marks) = v.run(&runner).await;
    assert_eq!(outcome, SUCCEEDED("app/ingest-2026-11-30"));
    assert_eq!(v.branch(), "app/ingest-2026-11-30");
    assert_eq!(v.git(&["rev-parse", "main"]), main_before);
    assert_eq!(
        v.subjects("main..HEAD"),
        [
            "feat: ingest 1 clippings into wiki (agent-memory)",
            "chore: stage 1 clippings for ingest"
        ]
    );
    // 자료는 raw/ 로(이름 정규화), 대기함은 비었다
    assert!(v.exists("raw/Agent Memory!.md"));
    assert!(!v.exists("Clippings/Agent Memory!.md"));
    let page = v.read("wiki/agent-memory.md");
    assert!(page.starts_with(
        "---\ntype: concept\ntopics: [agents]\nstatus: stub\nsources:\n  - \"raw/Agent Memory!.md\"\n  - \"https://ex.com/a\"\ncreated: \"2026-11-30\"\nupdated: \"2026-11-30\"\n---\n\n# 에이전트 기억\n"
    ), "{page}");
    assert!(
        v.read("wiki/INDEX.md")
            .contains("- [[wiki/agent-memory|에이전트 기억]]\n")
    );
    assert!(
        !v.read("wiki/INDEX.md")
            .contains("_No compiled wiki articles yet._")
    );
    assert!(
        v.read("wiki/INDEX.md")
            .contains("- [[wiki/topics/agents|Agents]]\n")
    );
    assert!(
        v.read("wiki/TOPIC_MAP.md")
            .contains("- [[wiki/topics/agents|Agents]]\n")
    );
    // 새 토픽 페이지 — 빈 글머리 없이 링크 한 줄
    assert_eq!(
        v.read("wiki/topics/agents.md"),
        "---\ntype: topic\nup:\n---\n\n# Agents\n\n## Related Notes\n\n- [[wiki/agent-memory|에이전트 기억]]\n"
    );
    let log = v.read("outputs/runs/2026-11-30-ingest-test-user.md");
    assert!(
        log.contains("processed: 1\nnew_notes: 1\nupdated_notes: 0"),
        "{log}"
    );
    assert!(log.contains("- Agent Memory!.md: wiki/agent-memory.md"));
    // 진행 — 초안 0/1(기다림) → 0/1(쓰는 중) → 1/1(페이지 1) → 정리
    let phases: Vec<PhaseRow> = events
        .iter()
        .filter_map(|e| match e {
            EngineEvent::Phase { phase, progress } => Some((
                *phase,
                progress
                    .as_ref()
                    .map(|p: &PhaseProgress| (p.done, p.total, p.pages)),
            )),
            _ => None,
        })
        .collect();
    assert_eq!(
        phases,
        [
            (Phase::Draft, Some((0, 1, 0))),
            (Phase::Draft, Some((0, 1, 0))),
            (Phase::Draft, Some((1, 1, 1))),
            (Phase::Assemble, None),
        ]
    );
    assert_eq!(
        draft_sources(&events).last().unwrap(),
        &vec![row("에이전트 기억", SourceState::Done, &["에이전트 기억"])]
    );
    // 호출마다의 done 은 흘리지 않는다
    assert!(!events.iter().any(|e| matches!(e, EngineEvent::Done { .. })));
    let name = "Agent Memory!.md".to_string();
    assert_eq!(
        marks,
        [
            (name.clone(), QueueStatus::Pending),
            (name.clone(), QueueStatus::Processing),
            (name, QueueStatus::Done)
        ]
    );
    // 프롬프트에 원문·출처가 실린다
    let prompt = &runner.prompts()[0];
    assert!(prompt.contains("Source: 에이전트 기억 (https://ex.com/a)\n기억에 관한 글.\n"));
}

#[tokio::test]
async fn edits_made_before_the_run_are_saved_on_main_first() {
    let v = Vault::new(&[
        ("wiki/old.md", "# 옛 문서\n"),
        (
            "Clippings/a.md",
            &clipping("가", "https://ex.com/a", "본문"),
        ),
    ]);
    v.put("wiki/old.md", "# 옛 문서\n\n고친 줄\n");
    let runner = Fake::new(&v.path, vec![Reply::Text(page("ga", "가", "misc"))]);
    let (outcome, _, _) = v.run(&runner).await;
    assert_eq!(outcome, SUCCEEDED("app/ingest-2026-11-30"));
    let saved = v.subjects("main");
    assert!(saved[0].starts_with("save: "), "{saved:?}");
    assert_eq!(v.git(&["show", "main:wiki/old.md"]), "# 옛 문서\n\n고친 줄");
    // 결과 커밋에는 그 편집이 섞이지 않는다
    let files = v.git(&["diff", "--name-only", "main..HEAD"]);
    assert!(!files.contains("wiki/old.md"), "{files}");
}

#[tokio::test]
async fn a_second_run_the_same_day_takes_the_next_branch_name() {
    let v = Vault::new(&[(
        "Clippings/a.md",
        &clipping("가", "https://ex.com/a", "본문"),
    )]);
    let first = Fake::new(&v.path, vec![Reply::Text(page("ga", "가", "misc"))]);
    assert_eq!(v.run(&first).await.0, SUCCEEDED("app/ingest-2026-11-30"));
    // 승인 대기 브랜치를 두고 기본 브랜치로 돌아와 새 자료를 넣는다
    v.git(&["checkout", "-q", "main"]);
    v.put(
        "Clippings/b.md",
        &clipping("나", "https://ex.com/b", "둘째"),
    );
    let second = Fake::new(&v.path, vec![Reply::Text(page("na", "나", "misc"))]);
    assert_eq!(v.run(&second).await.0, SUCCEEDED("app/ingest-2026-11-30-2"));
    v.git(&["checkout", "-q", "main"]);
    v.put(
        "Clippings/c.md",
        &clipping("다", "https://ex.com/c", "셋째"),
    );
    let third = Fake::new(&v.path, vec![Reply::Text(page("da", "다", "misc"))]);
    assert_eq!(v.run(&third).await.0, SUCCEEDED("app/ingest-2026-11-30-3"));
}

#[tokio::test]
async fn a_run_that_moves_the_default_branch_fails_the_contract() {
    let v = Vault::new(&[(
        "Clippings/a.md",
        &clipping("가", "https://ex.com/a", "본문"),
    )]);
    let sneak: Act = Box::new(|vault: &Path| {
        let g = git();
        g.run(vault, &["commit", "-q", "--allow-empty", "-m", "sneak"])
            .unwrap();
        g.run(vault, &["branch", "-f", "main", "HEAD"]).unwrap();
    });
    let runner = Fake::new(&v.path, vec![Reply::Act(sneak, page("ga", "가", "misc"))]);
    let (outcome, _, _) = v.run(&runner).await;
    assert_eq!(
        outcome,
        IngestOutcome::failed(IngestFailure::WikiMoved {
            default_branch: "main".into()
        })
    );
}

#[tokio::test]
async fn canceling_puts_the_clippings_back_and_drops_the_work_branch() {
    // 옮길 때 이름을 다듬는 글자(`?`)를 넣는다 — Windows 는 그 글자로 파일을 만들지 못해 다듬을 것 없는 이름으로
    let clip = if cfg!(windows) {
        "Clippings/My Note.md"
    } else {
        "Clippings/My Note?.md"
    };
    let v = Vault::new(&[(clip, &clipping("가", "https://ex.com/a", "본문"))]);
    let runner = Fake::new(&v.path, vec![Reply::Cancel]);
    let (outcome, _, marks) = v.run(&runner).await;
    assert_eq!(outcome, IngestOutcome::Canceled { rewound: true });
    assert_eq!(v.branch(), "main");
    assert!(v.exists(clip));
    assert!(!v.exists("raw/My Note.md"));
    assert_eq!(v.git(&["branch", "--list", "app/*"]), "");
    assert_eq!(marks.last().unwrap().1, QueueStatus::Canceled);
}

/// 에이전트가 작업 브랜치에 흔적(커밋 안 한 파일·커밋)을 남긴 뒤 취소되면 되감기가 물러난다 — 남의 작업을 지우지 않고
/// 작업 브랜치를 남겨 승인에서 정리하게 한다(옛 판 rollbackPrepared 의 물러남 조건)
#[tokio::test]
async fn a_cancel_after_the_agent_left_work_keeps_the_work_branch() {
    for committed in [false, true] {
        let v = Vault::new(&[("Clippings/a.md", &clipping("A", "https://ex.com/a", "본문"))]);
        let act: Act = Box::new(move |vault: &Path| {
            fs::write(vault.join("wiki/stray.md"), "# stray\n").unwrap();
            if committed {
                let git = git();
                git.run(vault, &["add", "-A"]).unwrap();
                git.run(vault, &["commit", "-qm", "agent commit"]).unwrap();
            }
        });
        // 첫 답은 계약 위반(재시도 재료), 재시도 중 취소
        let runner = Fake::new(
            &v.path,
            vec![Reply::Act(act, "no blocks".into()), Reply::Cancel],
        );
        let (outcome, _, _) = v.run(&runner).await;
        assert_eq!(
            outcome,
            IngestOutcome::Canceled { rewound: false },
            "committed={committed}"
        );
        assert!(
            v.branch().starts_with("app/ingest-"),
            "committed={committed}"
        );
        assert!(v.exists("wiki/stray.md"));
        assert!(v.exists("raw/a.md"));
        assert!(!v.exists("Clippings/a.md"));
        assert_eq!(v.subjects("main"), vec!["init"]);
    }
}

#[tokio::test]
async fn drafts_that_break_the_contract_twice_write_nothing_and_rewind() {
    let v = Vault::new(&[(
        "Clippings/a.md",
        &clipping("가", "https://ex.com/a", "본문"),
    )]);
    let runner = Fake::new(&v.path, vec![Reply::Text("no blocks".into()), Reply::Fail]);
    let (outcome, _, marks) = v.run(&runner).await;
    assert_eq!(
        outcome,
        IngestOutcome::failed(IngestFailure::NoneWritten {
            count: 1,
            rewound: true
        })
    );
    // 두 번째 프롬프트는 사유를 붙인 다시 쓰기
    let prompts = runner.prompts();
    assert_eq!(prompts.len(), 2);
    assert!(prompts[1].ends_with(
        "\n\n다시 써 주세요. 문제: 경로가 wiki 케밥 규칙이 아니에요: no blocks — 출력은 펜스 블록만."
    ));
    assert_eq!(
        marks.last().unwrap(),
        &("a.md".to_string(), QueueStatus::Failed)
    );
    assert_eq!(v.branch(), "main");
    assert!(v.exists("Clippings/a.md"));
}

#[tokio::test]
async fn a_draft_over_an_existing_page_is_dropped_and_the_run_rewinds() {
    let v = Vault::new(&[
        ("wiki/ga.md", "---\ntype: concept\n---\n# 가\n"),
        (
            "Clippings/a.md",
            &clipping("가", "https://ex.com/a", "본문"),
        ),
    ]);
    let runner = Fake::new(&v.path, vec![Reply::Text(page("ga", "가", "misc"))]);
    let (outcome, _, _) = v.run(&runner).await;
    assert_eq!(
        outcome,
        IngestOutcome::failed(IngestFailure::AllOverlap { rewound: true })
    );
    assert_eq!(v.read("wiki/ga.md"), "---\ntype: concept\n---\n# 가\n");
    assert!(!v.exists("outputs/runs/2026-11-30-ingest-test-user.md"));
    assert_eq!(v.branch(), "main");
    assert_eq!(v.git(&["status", "--porcelain"]), "");
}

#[tokio::test]
async fn same_content_skips_the_draft_and_still_succeeds() {
    let text = clipping("가", "https://ex.com/a", "본문");
    let v = Vault::new(&[("raw/a.md", &text), ("Clippings/a.md", &text)]);
    let runner = Fake::new(&v.path, vec![]);
    let (outcome, _, marks) = v.run(&runner).await;
    assert_eq!(outcome, SUCCEEDED("app/ingest-2026-11-30"));
    assert!(runner.prompts().is_empty());
    assert!(v.exists("raw/a-1.md"));
    assert_eq!(
        marks.last().unwrap(),
        &("a.md".to_string(), QueueStatus::Skipped)
    );
}

#[tokio::test]
async fn a_reclipped_source_updates_the_note_that_cites_it() {
    let v = Vault::new(&[
        ("raw/old.md", &clipping("가", "https://ex.com/a", "옛 본문")),
        (
            "wiki/ga.md",
            "---\ntype: concept\ntopics: []\nstatus: stub\nsources:\n  - \"raw/old.md\"\ncreated: \"2026-01-02\"\nupdated: \"2026-01-02\"\n---\n\n# 가\n",
        ),
        (
            "Clippings/new.md",
            &clipping("가", "https://ex.com/a", "새 본문"),
        ),
    ]);
    let runner = Fake::new(&v.path, vec![Reply::Text(page("ga", "가 개정", "misc"))]);
    let (outcome, _, _) = v.run(&runner).await;
    assert_eq!(outcome, SUCCEEDED("app/ingest-2026-11-30"));
    assert!(runner.prompts()[0].contains("UPDATE these existing notes instead of creating duplicates.\nRewrite each target file fully, integrating the new material. Keep its path.\n--- FILE wiki/ga.md ---\n"));
    let page = v.read("wiki/ga.md");
    assert!(page.contains("sources:\n  - \"raw/old.md\"\n  - \"raw/new.md\"\n  - \"https://ex.com/a\"\ncreated: \"2026-01-02\"\nupdated: \"2026-11-30\""), "{page}");
    let log = v.read("outputs/runs/2026-11-30-ingest-test-user.md");
    assert!(log.contains("new_notes: 0\nupdated_notes: 1"));
}

#[tokio::test]
async fn many_clippings_go_in_batches_of_three() {
    let names = ["a", "b", "c", "d"];
    let clips: Vec<(String, String)> = names
        .iter()
        .map(|n| {
            (
                format!("Clippings/{n}.md"),
                clipping(n, &format!("https://ex.com/{n}"), &format!("{n} 본문")),
            )
        })
        .collect();
    let extra: Vec<(&str, &str)> = clips
        .iter()
        .map(|(r, t)| (r.as_str(), t.as_str()))
        .collect();
    let v = Vault::new(&extra);
    let batch = (0..3)
        .map(|i| {
            format!(
                "## SOURCE {}: raw/{}.md\n{}",
                i + 1,
                names[i],
                page(&format!("p-{}", names[i]), names[i], "misc")
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let runner = Fake::new(
        &v.path,
        vec![Reply::Text(batch), Reply::Text(page("p-d", "d", "misc"))],
    );
    let (outcome, _, _) = v.run(&runner).await;
    assert_eq!(outcome, SUCCEEDED("app/ingest-2026-11-30"));
    let prompts = runner.prompts();
    assert_eq!(prompts.len(), 2);
    assert!(prompts[0].contains("You receive 3 independent sources."));
    assert!(
        prompts[1].starts_with("You are drafting wiki article(s)")
            && !prompts[1].contains("SOURCE 1")
    );
    for n in names {
        assert!(v.exists(&format!("wiki/p-{n}.md")));
    }
}

/// 단계 이벤트 — (단계, 진행 수(마침, 전체, 페이지))
type PhaseRow = (Phase, Option<(u32, u32, u32)>);

/// 초안 진행 이벤트의 자료 줄 — (제목, 상태, 페이지 제목)
type SourceRow = (String, SourceState, Vec<String>);

fn draft_sources(events: &[EngineEvent]) -> Vec<Vec<SourceRow>> {
    events
        .iter()
        .filter_map(|e| match e {
            EngineEvent::Phase {
                progress: Some(p), ..
            } => Some(
                p.sources
                    .iter()
                    .map(|s| (s.title.clone(), s.state, s.pages.clone()))
                    .collect(),
            ),
            _ => None,
        })
        .collect()
}

fn row(title: &str, state: SourceState, pages: &[&str]) -> SourceRow {
    (
        title.to_string(),
        state,
        pages.iter().map(|p| (*p).to_string()).collect(),
    )
}

#[tokio::test]
async fn draft_sources_report_each_clipping_title_state_and_pages() {
    use SourceState::{Done, Waiting, Writing};
    let names = ["a", "b", "c", "d"];
    let clips: Vec<(String, String)> = names
        .iter()
        .map(|n| {
            (
                format!("Clippings/{n}.md"),
                clipping(n, &format!("https://ex.com/{n}"), &format!("{n} 본문")),
            )
        })
        .collect();
    let extra: Vec<(&str, &str)> = clips
        .iter()
        .map(|(r, t)| (r.as_str(), t.as_str()))
        .collect();
    let v = Vault::new(&extra);
    let batch = (0..3)
        .map(|i| {
            format!(
                "## SOURCE {}: raw/{}.md\n{}",
                i + 1,
                names[i],
                page(&format!("p-{}", names[i]), names[i], "misc")
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let runner = Fake::new(
        &v.path,
        vec![Reply::Text(batch), Reply::Text(page("p-d", "d", "misc"))],
    );
    let (outcome, events, _) = v.run(&runner).await;
    assert_eq!(outcome, SUCCEEDED("app/ingest-2026-11-30"));
    let snapshots = draft_sources(&events);
    // 처음엔 모두 기다림 → 묶음 셋이 쓰는 중 → 묶음이 끝나 페이지 제목과 함께 마침, 넷째가 쓰는 중 → 모두 마침
    assert_eq!(
        snapshots.first().unwrap(),
        &vec![
            row("a", Waiting, &[]),
            row("b", Waiting, &[]),
            row("c", Waiting, &[]),
            row("d", Waiting, &[]),
        ]
    );
    assert!(snapshots.contains(&vec![
        row("a", Writing, &[]),
        row("b", Writing, &[]),
        row("c", Writing, &[]),
        row("d", Waiting, &[]),
    ]));
    assert!(snapshots.contains(&vec![
        row("a", Done, &["a"]),
        row("b", Done, &["b"]),
        row("c", Done, &["c"]),
        row("d", Writing, &[]),
    ]));
    assert_eq!(
        snapshots.last().unwrap(),
        &vec![
            row("a", Done, &["a"]),
            row("b", Done, &["b"]),
            row("c", Done, &["c"]),
            row("d", Done, &["d"]),
        ]
    );
}

#[tokio::test]
async fn draft_sources_put_a_failed_batch_back_to_waiting_before_one_by_one() {
    use SourceState::{Waiting, Writing};
    let names = ["a", "b", "c", "d"];
    let clips: Vec<(String, String)> = names
        .iter()
        .map(|n| {
            (
                format!("Clippings/{n}.md"),
                clipping(n, &format!("https://ex.com/{n}"), &format!("{n} 본문")),
            )
        })
        .collect();
    let extra: Vec<(&str, &str)> = clips
        .iter()
        .map(|(r, t)| (r.as_str(), t.as_str()))
        .collect();
    let v = Vault::new(&extra);
    // 묶음이 두 번 다 계약을 못 지키면 낱개로 다시 쓴다
    let mut replies = vec![Reply::Text("x".into()), Reply::Text("x".into())];
    replies.extend(names.map(|n| Reply::Text(page(&format!("p-{n}"), n, "misc"))));
    let runner = Fake::new(&v.path, replies);
    let (outcome, events, _) = v.run(&runner).await;
    assert_eq!(outcome, SUCCEEDED("app/ingest-2026-11-30"));
    // 낱개 첫 호출 때 아직 안 보낸 자료는 기다림이다(묶음 때의 쓰는 중이 남지 않는다)
    assert!(draft_sources(&events).contains(&vec![
        row("a", Writing, &[]),
        row("b", Waiting, &[]),
        row("c", Waiting, &[]),
        row("d", Waiting, &[]),
    ]));
}

#[tokio::test]
async fn draft_sources_mark_a_same_content_clipping_skipped() {
    let text = clipping("가", "https://ex.com/a", "본문");
    let v = Vault::new(&[("raw/a.md", &text), ("Clippings/a.md", &text)]);
    let runner = Fake::new(&v.path, vec![]);
    let (_, events, _) = v.run(&runner).await;
    assert_eq!(
        draft_sources(&events).last().unwrap(),
        &vec![row("가", SourceState::Skipped, &[])]
    );
}

#[tokio::test]
async fn refusals_before_the_run_leave_the_vault_alone() {
    let v = Vault::new(&[]);
    let runner = Fake::new(&v.path, vec![]);
    assert_eq!(
        v.run(&runner).await.0,
        IngestOutcome::failed(IngestFailure::NothingQueued)
    );
    v.put("Clippings/a.md", "x");
    // 승인을 기다리는 위키 초안 — 페이지 커밋이 있어 되감지 않는다
    v.git(&["checkout", "-q", "-b", "app/ingest-2026-11-01"]);
    v.put("wiki/x.md", "# x\n");
    v.git(&["add", "wiki/x.md"]);
    v.git(&["commit", "-q", "-m", "feat: ingest"]);
    assert_eq!(
        v.run(&runner).await.0,
        IngestOutcome::failed(IngestFailure::DraftPending)
    );
    v.git(&["checkout", "-q", "-b", "feature/x"]);
    assert_eq!(
        v.run(&runner).await.0,
        IngestOutcome::failed(IngestFailure::TeamPending)
    );
    let bare = Vault::new(&[("Clippings/a.md", "x")]);
    bare.git(&["branch", "-m", "main", "trunk"]);
    assert_eq!(
        bare.run(&runner).await.0,
        IngestOutcome::failed(IngestFailure::NoDefaultBranch)
    );
    assert!(runner.prompts().is_empty());
}

#[tokio::test]
async fn a_work_branch_stranded_by_a_crash_is_rewound_before_the_next_run() {
    let v = Vault::new(&[(
        "Clippings/a.md",
        &clipping("가", "https://ex.com/a", "본문"),
    )]);
    // 준비만 하고 꺼진 앱 — 작업 브랜치에 이동 커밋만 남았다
    doki_ingest::prepare::prepare_pipeline(&v.git, &v.path, DATE)
        .unwrap()
        .unwrap();
    assert_eq!(v.branch(), "app/ingest-2026-11-30");
    let runner = Fake::new(&v.path, vec![Reply::Text(page("ga", "가", "misc"))]);
    let (outcome, _, _) = v.run(&runner).await;
    // 되감은 뒤 같은 이름으로 다시 만든다
    assert_eq!(outcome, SUCCEEDED("app/ingest-2026-11-30"));
    assert_eq!(v.subjects("main..HEAD").len(), 2);
}
