//! AI 점검 답 풀기와 같은 내용 합치기(AC-25). Electron 판 `ai-lint.test.ts`·`merge-pages.test.ts`·`merge-service.test.ts` 를 옮겼다.
//! 합치기를 받으면 옛 제목·별칭이 남길 페이지 aliases 에 남고, 다른 문서의 링크가 남길 페이지로 바뀌고(코드 안은 그대로),
//! 지울 파일이 사라지는 것이 `edit:` 커밋 하나다. 바로 되돌리면 `undo:` 커밋 하나로 두 페이지가 돌아온다.
//! ui-hangul-ignore: 테스트 픽스처 본문

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use doki_git::{Git, GitRuntime, host_target};
use doki_lint::{
    AliasRefusal, LintUnparsed, MergeApplyInput, MergeFailure, SemanticKind, SemanticLintResult,
    apply_merge, parse_semantic_lint, read_merge_pair, set_aliases, undo_merge,
};
use doki_wiki::parse_wiki_page;

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../src-tauri/resources/git")
        .join(host_target());
    let empty = std::env::temp_dir().join("doki-lint-empty.gitconfig");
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

const KEEP: &str = "wiki/rust-ownership.md";
const DROP: &str = "wiki/borrowing.md";
const KEEP_TEXT: &str = "---\ntype: concept\naliases:\n  - 소유권\nsources: []\n---\n\n# 러스트 소유권\n\n값마다 주인이 하나다.\n";
const DROP_TEXT: &str =
    "---\ntype: concept\naliases: [빌림]\n---\n\n# 빌림 규칙\n\n참조는 빌린다.\n";
const INDEX_TEXT: &str = "# 목차\n\n- [[borrowing]]\n- [[borrowing#규칙|빌림]]\n- [[rust-ownership]]\n- [[rust-ownership]]\n- `[[borrowing]]` 은 코드다\n\n```\n[[borrowing]]\n```\n";
const NOTES_TEXT: &str = "# 메모\n\n[[rust-ownership]] 와 [[wiki/borrowing|빌린 것]] 을 본다. [[rust-ownership]]\n\n| 이름 | 링크 |\n| --- | --- |\n| 빌림 | [[borrowing\\|빌림]] |\n\nhttps://example.com/[[borrowing]]\n";
const MERGED: &str = "# 러스트 소유권\n\n값마다 주인이 하나다. 참조는 빌린다.\n";

struct Vault {
    _dir: tempfile::TempDir,
    path: PathBuf,
    git: Git,
}

impl Vault {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = fs::canonicalize(dir.path()).unwrap();
        let v = Self {
            _dir: dir,
            path,
            git: git(),
        };
        for (rel, text) in [
            ("VAULT_RULES.md", "# rules\n"),
            (KEEP, KEEP_TEXT),
            (DROP, DROP_TEXT),
            ("wiki/INDEX.md", INDEX_TEXT),
            ("projects/demo/notes.md", NOTES_TEXT),
        ] {
            v.put(rel, text);
        }
        v.run(&["init", "-q", "-b", "main"]);
        v.run(&["config", "user.name", "Test User"]);
        v.run(&["config", "user.email", "t@example.com"]);
        v.run(&["add", "-A"]);
        v.run(&["commit", "-qm", "chore: seed"]);
        v
    }

    fn put(&self, rel: &str, text: &str) {
        let full = self.path.join(rel);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, text).unwrap();
    }

    fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.path.join(rel)).unwrap()
    }

    fn run(&self, args: &[&str]) -> String {
        self.git.run(&self.path, args).unwrap()
    }

    fn count(&self) -> usize {
        self.run(&["rev-list", "--count", "HEAD"])
            .trim()
            .parse()
            .unwrap()
    }

    fn subject(&self) -> String {
        self.run(&["log", "-1", "--format=%s"]).trim().to_string()
    }

    fn input(&self) -> MergeApplyInput {
        let draft = read_merge_pair(&self.git, &self.path, DROP, KEEP).unwrap();
        MergeApplyInput {
            keep: draft.keep.rel,
            drop: draft.drop.rel,
            body: MERGED.into(),
            keep_hash: draft.keep.hash,
            drop_hash: draft.drop.hash,
        }
    }
}

fn path(v: &Vault) -> &Path {
    &v.path
}

#[test]
fn answers_become_findings_and_bad_blocks_are_dropped() {
    let titles = vec!["러스트 소유권".to_string()];
    let text = [
        "앞 산문은 버린다",
        "---LINT: duplicate|high|같은 개념|wiki/a.md + wiki/b.md---",
        "둘 다 소유권을 다룬다",
        "---END LINT---",
        "---LINT: duplicate|low|한 파일|wiki/a.md + wiki/A.md---",
        "대소문자만 다르다",
        "---END LINT---",
        "---LINT: duplicate|low|위키 밖|wiki/a.md + VAULT_RULES.md---",
        "x",
        "---END LINT---",
        "---LINT: missing-page|medium|러스트 소유권|wiki/x.md---",
        "이미 있는 제목",
        "---END LINT---",
        "---LINT: outdated|urgent|심각도 틀림|wiki/x.md---",
        "x",
        "---END LINT---",
        "---LINT: contradiction|medium|두 날짜|wiki/c.md---\r",
        "날짜가 다르다\r",
        "---END LINT---\r",
    ]
    .join("\n");
    let SemanticLintResult::Found { findings } = parse_semantic_lint(&text, &titles) else {
        panic!("expected findings");
    };
    assert_eq!(findings.len(), 2, "{findings:?}");
    assert_eq!(findings[0].kind, SemanticKind::Duplicate);
    assert_eq!(findings[0].rel, "wiki/a.md");
    assert_eq!(findings[0].rel2.as_deref(), Some("wiki/b.md"));
    assert_eq!(findings[0].detail, "둘 다 소유권을 다룬다");
    assert_eq!(findings[1].kind, SemanticKind::Contradiction);
    assert_eq!(findings[1].rel2, None);

    assert_eq!(
        parse_semantic_lint("문제 없음", &titles),
        SemanticLintResult::Clean
    );
    assert_eq!(
        parse_semantic_lint("---LINT: outdated|low|끊김|wiki/x.md---\n설명", &titles),
        SemanticLintResult::Unparsed {
            reason: LintUnparsed::CutOff
        }
    );
    assert_eq!(
        parse_semantic_lint("잘 모르겠다", &titles),
        SemanticLintResult::Unparsed {
            reason: LintUnparsed::Unreadable
        }
    );
}

#[test]
fn the_more_linked_page_stays_and_the_draft_counts_links_to_fix() {
    let v = Vault::new();
    let draft = read_merge_pair(&v.git, path(&v), DROP, KEEP).unwrap();
    assert_eq!(draft.keep.rel, KEEP);
    assert_eq!(draft.drop.rel, DROP);
    assert_eq!(draft.keep.title, "러스트 소유권");
    let edits: Vec<(String, u32)> = draft.edits.into_iter().map(|e| (e.rel, e.count)).collect();
    assert_eq!(
        edits,
        vec![
            ("projects/demo/notes.md".to_string(), 2),
            ("wiki/INDEX.md".to_string(), 2)
        ]
    );
    assert_eq!(
        read_merge_pair(&v.git, path(&v), KEEP, "wiki/../VAULT_RULES.md").unwrap_err(),
        MergeFailure::OnlyWiki
    );
    assert_eq!(
        read_merge_pair(&v.git, path(&v), KEEP, "wiki/gone.md").unwrap_err(),
        MergeFailure::PageGone {
            name: "gone".into()
        }
    );
}

#[test]
fn accepting_keeps_old_names_fixes_links_and_drops_the_page_in_one_edit_commit() {
    let v = Vault::new();
    let before = v.count();
    let applied = apply_merge(&v.git, path(&v), &v.input()).unwrap();
    assert_eq!(applied.edited, 2);
    assert_eq!(v.count(), before + 1, "one commit");
    assert_eq!(v.subject(), "edit: merge borrowing into rust-ownership");
    assert_eq!(v.run(&["rev-parse", "HEAD"]).trim(), applied.commit);
    assert_eq!(v.run(&["status", "--porcelain"]), "", "nothing left behind");
    let touched = v.run(&["show", "--name-status", "--format=", "HEAD"]);
    let mut touched: Vec<&str> = touched.lines().collect();
    touched.sort_unstable();
    assert_eq!(
        touched,
        vec![
            "D\twiki/borrowing.md",
            "M\tprojects/demo/notes.md",
            "M\twiki/INDEX.md",
            "M\twiki/rust-ownership.md"
        ]
    );
    assert!(!v.path.join(DROP).exists());

    // 옛 제목·별칭이 남길 페이지 이름으로 남는다 — 그 이름의 링크·검색이 끊기지 않는다
    let keep = v.read(KEEP);
    let page = parse_wiki_page(KEEP, &keep);
    let fm = page.frontmatter.unwrap();
    assert_eq!(
        fm["aliases"],
        serde_json::json!(["소유권", "빌림 규칙", "빌림"])
    );
    assert_eq!(fm["type"], "concept");
    assert_eq!(fm["sources"], serde_json::json!([]));
    assert!(keep.ends_with(MERGED), "{keep}");

    assert_eq!(
        v.read("wiki/INDEX.md"),
        "# 목차\n\n- [[rust-ownership]]\n- [[rust-ownership#규칙|빌림]]\n- [[rust-ownership]]\n- [[rust-ownership]]\n- `[[borrowing]]` 은 코드다\n\n```\n[[borrowing]]\n```\n"
    );
    assert_eq!(
        v.read("projects/demo/notes.md"),
        "# 메모\n\n[[rust-ownership]] 와 [[rust-ownership|빌린 것]] 을 본다. [[rust-ownership]]\n\n| 이름 | 링크 |\n| --- | --- |\n| 빌림 | [[rust-ownership\\|빌림]] |\n\nhttps://example.com/[[borrowing]]\n"
    );
}

#[test]
fn undo_brings_both_pages_back_in_one_undo_commit() {
    let v = Vault::new();
    let applied = apply_merge(&v.git, path(&v), &v.input()).unwrap();
    let before = v.count();
    let undone = undo_merge(&v.git, path(&v), &applied.commit).unwrap();
    assert_eq!(v.count(), before + 1);
    assert_eq!(v.subject(), "undo: merge borrowing");
    assert_eq!(v.run(&["rev-parse", "HEAD"]).trim(), undone);
    assert_eq!(v.read(KEEP), KEEP_TEXT);
    assert_eq!(v.read(DROP), DROP_TEXT);
    assert_eq!(v.read("wiki/INDEX.md"), INDEX_TEXT);
    assert_eq!(v.read("projects/demo/notes.md"), NOTES_TEXT);
    assert_eq!(v.run(&["status", "--porcelain"]), "");
    // 같은 커밋을 두 번 되돌리지 않는다 — 맨 위가 바뀌었다
    assert_eq!(
        undo_merge(&v.git, path(&v), &applied.commit).unwrap_err(),
        MergeFailure::UndoChanged
    );
}

#[test]
fn undo_is_refused_after_another_commit_or_with_unsaved_changes() {
    let v = Vault::new();
    let applied = apply_merge(&v.git, path(&v), &v.input()).unwrap();
    v.put(KEEP, "# 고침\n");
    assert_eq!(
        undo_merge(&v.git, path(&v), &applied.commit).unwrap_err(),
        MergeFailure::UndoUnsaved
    );
    v.run(&["commit", "-qam", "edit: rust-ownership"]);
    assert_eq!(
        undo_merge(&v.git, path(&v), &applied.commit).unwrap_err(),
        MergeFailure::UndoChanged
    );
    let head = v.run(&["rev-parse", "HEAD"]).trim().to_string();
    assert_eq!(
        undo_merge(&v.git, path(&v), &head).unwrap_err(),
        MergeFailure::UndoMissing,
        "not a merge commit"
    );
    assert_eq!(
        undo_merge(&v.git, path(&v), "HEAD").unwrap_err(),
        MergeFailure::UndoMissing
    );
}

#[test]
fn a_page_changed_after_the_proposal_or_unsaved_links_are_not_merged() {
    let v = Vault::new();
    let input = v.input();
    let before = v.count();
    v.put(DROP, "# 빌림 규칙\n\n바뀌었다.\n");
    assert_eq!(
        apply_merge(&v.git, path(&v), &input).unwrap_err(),
        MergeFailure::Stale
    );
    v.run(&["checkout", "--", DROP]);
    v.put("wiki/INDEX.md", &format!("{INDEX_TEXT}저장 안 함\n"));
    assert_eq!(
        apply_merge(&v.git, path(&v), &input).unwrap_err(),
        MergeFailure::Dirty
    );
    v.run(&["checkout", "--", "wiki/INDEX.md"]);
    let empty = MergeApplyInput {
        body: " \n".into(),
        ..input.clone()
    };
    assert_eq!(
        apply_merge(&v.git, path(&v), &empty).unwrap_err(),
        MergeFailure::Empty
    );
    v.run(&["checkout", "-qb", "app/ingest-2026-12-01"]);
    assert_eq!(
        apply_merge(&v.git, path(&v), &input).unwrap_err(),
        MergeFailure::DraftPending
    );
    assert_eq!(v.count(), before, "nothing committed");
    assert!(v.path.join(DROP).exists());
}

#[test]
fn aliases_are_written_as_a_list_without_touching_other_properties() {
    let names = vec![
        "옛 이름".to_string(),
        "true".to_string(),
        "a: b".to_string(),
    ];
    let crlf = "---\r\ntitle: x\r\naliases: [old]\r\ntags:\r\n  - t\r\n---\r\n본문\r\n";
    let out = set_aliases(crlf, &names).unwrap();
    assert_eq!(
        out,
        "---\r\ntitle: x\r\naliases:\r\n  - 옛 이름\r\n  - \"true\"\r\n  - \"a: b\"\r\ntags:\r\n  - t\r\n---\r\n본문\r\n"
    );
    assert_eq!(
        set_aliases("본문\n", &names[..1]).unwrap(),
        "---\naliases:\n  - 옛 이름\n---\n본문\n"
    );
    assert_eq!(
        set_aliases("---\ntype: a\n---\n본문\n", &names[..1]).unwrap(),
        "---\ntype: a\naliases:\n  - 옛 이름\n---\n본문\n"
    );
    assert_eq!(
        set_aliases("---\n- a\n- b\n---\n본문\n", &names[..1]).unwrap_err(),
        AliasRefusal::NotMap
    );
    assert_eq!(
        set_aliases("---\na: [\n---\n본문\n", &names[..1]).unwrap_err(),
        AliasRefusal::Unreadable
    );
}
