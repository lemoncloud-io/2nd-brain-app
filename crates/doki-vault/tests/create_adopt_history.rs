//! 보관함 만들기·템플릿·보관함으로 쓰기·첫 질문 답·문서 기록 — Electron 판 vault-service·vault-templates·adopt-vault·purpose·doc-history
//! 테스트 사례(AC-12). 저장소 준비도 번들 git 으로 한다. ui-hangul-ignore: 테스트 주석·픽스처 본문

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use doki_git::{Git, GitRuntime, GithubUser, host_target};
use doki_vault::{
    DEFAULT_PURPOSE, DocVersionKind, SetupFailure, VAULT_TEMPLATES, VaultKind, adopt_preview,
    adopt_vault, adoptable_notes, apply_vault_template, create_vault, doc_at, doc_history,
    find_vault_template, new_vault_dir, open_vault, sha256_hex, write_purpose,
};
use serde_json::Value;

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../src-tauri/resources/git")
        .join(host_target());
    let tmp = std::env::temp_dir().join("doki-vault-create-empty.gitconfig");
    fs::write(&tmp, "").unwrap();
    let mut base: BTreeMap<String, String> = std::env::vars().collect();
    base.retain(|k, _| !k.starts_with("GIT_"));
    base.insert(
        "GIT_CONFIG_GLOBAL".into(),
        tmp.to_string_lossy().into_owned(),
    );
    base.insert(
        "GIT_CONFIG_SYSTEM".into(),
        tmp.to_string_lossy().into_owned(),
    );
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

fn run(git: &Git, dir: &Path, args: &[&str]) -> String {
    git.run(dir, args).unwrap().trim().to_string()
}

fn subjects(git: &Git, dir: &Path) -> Vec<String> {
    run(git, dir, &["log", "--format=%s"])
        .lines()
        .map(str::to_string)
        .collect()
}

fn write(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// 폴더 안 모든 파일의 해시 — `.git` 은 뺀다
fn snapshot(dir: &Path) -> BTreeMap<String, String> {
    fn walk(root: &Path, at: &Path, out: &mut BTreeMap<String, String>) {
        for entry in fs::read_dir(at).unwrap() {
            let entry = entry.unwrap();
            if entry.file_name() == ".git" {
                continue;
            }
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(
                    rel,
                    sha256_hex(&String::from_utf8_lossy(&fs::read(&path).unwrap())),
                );
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

fn names(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

// ---- 새 보관함 자리 ----

#[test]
fn new_vault_dir_uses_an_empty_pick_or_makes_a_numbered_folder_inside() {
    let tmp = tempfile::tempdir().unwrap();
    let empty = tmp.path().join("empty");
    fs::create_dir(&empty).unwrap();
    assert_eq!(new_vault_dir(&empty, false).unwrap(), empty);
    let full = tmp.path().join("docs");
    fs::create_dir(&full).unwrap();
    fs::write(full.join("a.txt"), "x").unwrap();
    assert_eq!(new_vault_dir(&full, false).unwrap(), full.join("Doki"));
    // 만든 빈 폴더는 다시 쓰고, 차 있으면 번호를 붙인다
    assert_eq!(new_vault_dir(&full, false).unwrap(), full.join("Doki"));
    fs::write(full.join("Doki/x"), "x").unwrap();
    assert_eq!(new_vault_dir(&full, false).unwrap(), full.join("Doki-2"));
    // inside 면 빈 폴더여도 안에 만든다
    let parent = tmp.path().join("parent");
    fs::create_dir(&parent).unwrap();
    assert_eq!(new_vault_dir(&parent, true).unwrap(), parent.join("Doki"));
}

// ---- 만들기 ----

#[test]
fn creating_copies_the_skeleton_restores_keep_dirs_and_commits_on_main() {
    let git = git();
    let tmp = tempfile::tempdir().unwrap();
    // 번들이 .gitkeep 을 빼도 빈 필수 폴더를 만든다
    let bare = tmp.path().join("skeleton");
    fs::create_dir(&bare).unwrap();
    for entry in [
        "VAULT_RULES.md",
        "wiki/INDEX.md",
        "wiki/TOPIC_MAP.md",
        "templates/topic-page.md",
    ] {
        let from = skeleton().join(entry);
        write(&bare, entry, &fs::read_to_string(from).unwrap());
    }
    let dir = tmp.path().join("v");
    fs::create_dir(&dir).unwrap();
    create_vault(&git, &dir, &bare, None).unwrap();
    for keep in ["raw", "Clippings", "outputs/runs", "wiki/topics"] {
        assert!(dir.join(keep).join(".gitkeep").is_file(), "{keep}");
    }
    // 번들이 .gitignore 를 빼도 개인 노트(private/)는 커밋되지 않는다
    assert!(
        fs::read_to_string(dir.join(".gitignore"))
            .unwrap()
            .lines()
            .any(|l| l == "private/")
    );
    assert_eq!(open_vault(&dir), Ok(VaultKind::Full));
    assert_eq!(run(&git, &dir, &["branch", "--show-current"]), "main");
    assert_eq!(subjects(&git, &dir), ["chore: create vault"]);
    assert_eq!(run(&git, &dir, &["status", "--porcelain"]), "");
    // purpose.md 는 첫 커밋에 — 앱 이름으로, 로컬 설정에도 앱 이름
    assert!(run(&git, &dir, &["show", "--name-only", "--format=", "HEAD"]).contains("purpose.md"));
    assert_eq!(
        run(&git, &dir, &["log", "--format=%an <%ae>"]),
        "Doki <vault@doki.local>"
    );
    assert_eq!(run(&git, &dir, &["config", "--local", "user.name"]), "Doki");
    assert_eq!(
        run(&git, &dir, &["config", "--local", "user.email"]),
        "vault@doki.local"
    );
}

#[test]
fn creating_refuses_non_empty_folders_and_clears_a_failed_seed() {
    let git = git();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("v");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("a.md"), "x").unwrap();
    assert_eq!(
        create_vault(&git, &dir, &skeleton(), None),
        Err(SetupFailure::EmptyOnly)
    );
    assert_eq!(fs::read_to_string(dir.join("a.md")).unwrap(), "x");
    assert_eq!(
        create_vault(&git, &tmp.path().join("none"), &skeleton(), None),
        Err(SetupFailure::NoFolder)
    );
    let empty = tmp.path().join("e");
    fs::create_dir(&empty).unwrap();
    assert!(matches!(
        create_vault(&git, &empty, &tmp.path().join("no-skeleton"), None),
        Err(SetupFailure::NoSkeleton { .. })
    ));
    // git 이 실패하면(어디도 가리키지 않는 .git 파일이 뼈대에 섞임) 복사한 것을 치워 같은 폴더로 다시 만든다
    let broken = tmp.path().join("broken-skeleton");
    fs::create_dir(&broken).unwrap();
    write(&broken, "VAULT_RULES.md", "# r\n");
    fs::write(broken.join(".git"), "gitdir: /nowhere\n").unwrap();
    assert_eq!(
        create_vault(&git, &empty, &broken, None),
        Err(SetupFailure::SeedFailed)
    );
    assert!(names(&empty).is_empty(), "{:?}", names(&empty));
    create_vault(&git, &empty, &skeleton(), None).unwrap();
}

#[test]
fn templates_seed_topics_and_unknown_or_unfit_ones_write_nothing() {
    let git = git();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("v");
    fs::create_dir(&dir).unwrap();
    create_vault(&git, &dir, &skeleton(), Some("research")).unwrap();
    let index = fs::read_to_string(dir.join("wiki/INDEX.md")).unwrap();
    assert!(index.contains("- [[topics/research-questions]] — 지금 답을 찾고 있는 질문"));
    assert!(!index.contains("_No topics yet._"));
    assert!(
        fs::read_to_string(dir.join("wiki/TOPIC_MAP.md"))
            .unwrap()
            .contains("[[topics/findings]]")
    );
    let page = fs::read_to_string(dir.join("wiki/topics/methods.md")).unwrap();
    assert!(
        page.starts_with(
            "---\ntype: topic\nup:\n---\n\n# Methods\n\n조사·실험에 쓰는 방법과 도구\n"
        )
    );
    assert_eq!(
        run(&git, &dir, &["status", "--porcelain"]),
        "",
        "topics ride in the first commit"
    );

    // 템플릿 없이 만들면 뼈대 그대로
    let plain = tmp.path().join("plain");
    fs::create_dir(&plain).unwrap();
    create_vault(&git, &plain, &skeleton(), None).unwrap();
    assert!(
        fs::read_to_string(plain.join("wiki/INDEX.md"))
            .unwrap()
            .contains("_No topics yet._")
    );

    let empty = tmp.path().join("e");
    fs::create_dir(&empty).unwrap();
    assert_eq!(
        create_vault(&git, &empty, &skeleton(), Some("nope")),
        Err(SetupFailure::UnknownTemplate {
            name: "nope".into()
        })
    );
    assert!(names(&empty).is_empty());
    // 자리표시 없는 뼈대 — 쓰기 전에 거절
    let unfit = tmp.path().join("unfit");
    fs::create_dir(&unfit).unwrap();
    write(&unfit, "wiki/INDEX.md", "# 목차\n");
    write(&unfit, "wiki/TOPIC_MAP.md", "# 지도\n_No topics yet._\n");
    assert!(matches!(
        create_vault(&git, &empty, &unfit, Some("work")),
        Err(SetupFailure::TemplateNoPlaceholder { path }) if path.ends_with("INDEX.md")
    ));
    assert!(names(&empty).is_empty());
}

#[test]
fn applying_a_template_touches_neither_file_unless_both_have_the_placeholder() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(dir, "wiki/INDEX.md", "# 목차\n\n_No topics yet._\n");
    write(dir, "wiki/TOPIC_MAP.md", "# 지도\n");
    let reading = find_vault_template("reading").unwrap();
    assert!(apply_vault_template(dir, reading).is_err());
    assert_eq!(
        fs::read_to_string(dir.join("wiki/INDEX.md")).unwrap(),
        "# 목차\n\n_No topics yet._\n"
    );
    assert!(!dir.join("wiki/topics/books.md").exists());
}

#[test]
fn the_template_table_matches_the_shared_typescript_table() {
    let raw = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vault-templates.json"),
    )
    .unwrap();
    let want: Value = serde_json::from_str(&raw).unwrap();
    let have: Vec<Value> = VAULT_TEMPLATES
        .iter()
        .map(|t| {
            serde_json::json!({
                "id": t.id,
                "topics": t.topics.iter().map(|p| serde_json::json!({
                    "slug": p.slug, "title": p.title, "description": p.description
                })).collect::<Vec<_>>()
            })
        })
        .collect();
    assert_eq!(want["templates"], Value::Array(have));
}

// ---- 첫 질문 답 ----

#[test]
fn the_first_answer_becomes_the_goal_in_its_own_commit_unless_a_person_already_wrote_one() {
    let git = git();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("v");
    fs::create_dir(&dir).unwrap();
    create_vault(&git, &dir, &skeleton(), None).unwrap();
    assert!(write_purpose(
        &git,
        &dir,
        "  회사   리서치를\n모은다 $& $' "
    ));
    let text = fs::read_to_string(dir.join("purpose.md")).unwrap();
    assert!(text.contains("- 회사 리서치를 모은다 $& $'\n"), "{text}");
    assert_eq!(subjects(&git, &dir)[0], "chore: set vault purpose");
    assert_eq!(run(&git, &dir, &["status", "--porcelain"]), "");
    // 사람이 고친 purpose.md 는 덮지 않는다
    fs::write(dir.join("purpose.md"), "내 방향\n").unwrap();
    assert!(write_purpose(&git, &dir, "다른 답"));
    assert_eq!(
        fs::read_to_string(dir.join("purpose.md")).unwrap(),
        "내 방향\n"
    );
    // 빈 답은 아무것도 쓰지 않는다
    assert!(write_purpose(&git, &dir, "   "));
    // 커밋하지 못하면(git 없는 폴더) 원래대로 두고 false — 답은 설정에 남는다
    let plain = tmp.path().join("plain");
    fs::create_dir(&plain).unwrap();
    fs::write(plain.join("purpose.md"), DEFAULT_PURPOSE).unwrap();
    assert!(!write_purpose(&git, &plain, "답"));
    assert_eq!(
        fs::read_to_string(plain.join("purpose.md")).unwrap(),
        DEFAULT_PURPOSE
    );
}

// ---- 보관함으로 쓰기 ----

/// Obsidian 보관함 모양 — 노트·하위 폴더·양식·설정·첨부
fn obsidian() -> (tempfile::TempDir, PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("notes");
    write(&dir, ".obsidian/app.json", "{\"x\":1}\n");
    write(&dir, "Home.md", "# 홈\n\n[[plan]]\n");
    write(
        &dir,
        "projects/alpha/plan.md",
        "---\ntags: [a]\n---\n# 계획\n",
    );
    write(&dir, "projects/Home.md", "# 다른 홈\n");
    write(&dir, "templates/daily.md", "# {{date}}\n");
    fs::create_dir_all(dir.join("attachments")).unwrap();
    fs::write(dir.join("attachments/pic.png"), [1u8, 2, 3]).unwrap();
    (root, dir)
}

#[test]
fn adopting_keeps_every_file_adds_the_skeleton_queues_copies_and_starts_git() {
    let git = git();
    let (_root, dir) = obsidian();
    let before = snapshot(&dir);
    assert_eq!(
        adoptable_notes(&dir).unwrap(),
        ["Home.md", "projects/Home.md", "projects/alpha/plan.md"]
    );
    let adopted = adopt_vault(&git, &dir, &skeleton()).unwrap();
    assert_eq!((adopted.queued, adopted.kept.len()), (3, 0));
    let after = snapshot(&dir);
    for (rel, hash) in &before {
        assert_eq!(after.get(rel), Some(hash), "{rel}");
    }
    assert_eq!(open_vault(&dir), Ok(VaultKind::Full));
    assert_eq!(
        names(&dir.join("Clippings")),
        [".gitkeep", "Home-1.md", "Home.md", "plan.md"]
    );
    assert_eq!(
        fs::read_to_string(dir.join("Clippings/plan.md")).unwrap(),
        "---\ntags: [a]\n---\n# 계획\n"
    );
    assert_eq!(subjects(&git, &dir), ["chore: adopt vault"]);
    assert_eq!(run(&git, &dir, &["status", "--porcelain"]), "");
    assert!(dir.join("purpose.md").is_file());
}

#[test]
fn adopting_keeps_same_named_files_and_only_appends_missing_gitignore_lines() {
    let git = git();
    let (_root, dir) = obsidian();
    write(&dir, "wiki/INDEX.md", "# 내 목차\n");
    write(&dir, ".gitignore", ".DS_Store\nsecret/\n");
    write(&dir, "purpose.md", "내 방향\n");
    let adopted = adopt_vault(&git, &dir, &skeleton()).unwrap();
    assert_eq!(adopted.kept, ["wiki/INDEX.md"]);
    assert_eq!(
        fs::read_to_string(dir.join("wiki/INDEX.md")).unwrap(),
        "# 내 목차\n"
    );
    assert_eq!(
        fs::read_to_string(dir.join("purpose.md")).unwrap(),
        "내 방향\n"
    );
    let ignore = fs::read_to_string(dir.join(".gitignore")).unwrap();
    assert!(ignore.starts_with(".DS_Store\nsecret/\n"), "{ignore}");
    assert_eq!(ignore.matches(".DS_Store").count(), 1, "{ignore}");
    assert!(ignore.contains(".obsidian/workspace*.json"), "{ignore}");
    // 끝 줄바꿈이 없던 .gitignore 도 줄을 붙여 쓰지 않는다
    let (_root2, dir2) = obsidian();
    write(&dir2, ".gitignore", "secret/");
    adopt_vault(&git, &dir2, &skeleton()).unwrap();
    assert!(
        fs::read_to_string(dir2.join(".gitignore"))
            .unwrap()
            .starts_with("secret/\n")
    );
}

#[test]
fn adopting_a_git_folder_commits_only_what_the_app_added() {
    let git = git();
    let (_root, dir) = obsidian();
    run(&git, &dir, &["init", "-q", "-b", "trunk"]);
    run(&git, &dir, &["add", "-A"]);
    run(
        &git,
        &dir,
        &[
            "-c",
            "user.name=me",
            "-c",
            "user.email=me@x",
            "commit",
            "-qm",
            "my notes",
        ],
    );
    // 고치는 중이라 스테이지해 둔 변경과, 스테이지하지 않은 변경
    fs::write(dir.join("Home.md"), "# 홈\n\n고치는 중\n").unwrap();
    run(&git, &dir, &["add", "Home.md"]);
    fs::write(dir.join("projects/Home.md"), "# 다른 홈 고침\n").unwrap();
    let adopted = adopt_vault(&git, &dir, &skeleton()).unwrap();
    assert_eq!(adopted.queued, 3);
    assert_eq!(run(&git, &dir, &["branch", "--show-current"]), "trunk");
    assert_eq!(subjects(&git, &dir), ["chore: adopt vault", "my notes"]);
    let committed = run(&git, &dir, &["show", "--name-only", "--format=", "HEAD"]);
    assert!(
        !committed
            .lines()
            .any(|l| l == "Home.md" || l == "projects/Home.md"),
        "{committed}"
    );
    assert!(committed.lines().any(|l| l == "VAULT_RULES.md"));
    assert_eq!(
        run(&git, &dir, &["diff", "--cached", "--name-only"]),
        "Home.md"
    );
    assert_eq!(
        run(&git, &dir, &["diff", "--name-only"]),
        "projects/Home.md"
    );
    // 그 사람의 git 설정(이름)은 건드리지 않는다
    assert!(
        git.run(&dir, &["config", "--local", "--get", "user.name"])
            .is_err()
    );
}

#[test]
fn a_commit_refused_mid_merge_leaves_neither_files_nor_staged_entries() {
    let git = git();
    let (_root, dir) = obsidian();
    let me = ["-c", "user.name=me", "-c", "user.email=me@x"];
    run(&git, &dir, &["init", "-q", "-b", "main"]);
    run(&git, &dir, &["add", "-A"]);
    run(&git, &dir, &[&me[..], &["commit", "-qm", "base"]].concat());
    run(&git, &dir, &["checkout", "-qb", "other"]);
    fs::write(dir.join("Home.md"), "# 다른 쪽\n").unwrap();
    run(
        &git,
        &dir,
        &[&me[..], &["commit", "-qam", "other"]].concat(),
    );
    run(&git, &dir, &["checkout", "-q", "main"]);
    fs::write(dir.join("Home.md"), "# 이쪽\n").unwrap();
    run(&git, &dir, &[&me[..], &["commit", "-qam", "mine"]].concat());
    // 충돌한 병합 한가운데 — 경로를 준 commit 은 git 이 거절한다
    assert!(
        git.run(&dir, &[&me[..], &["merge", "-q", "other"]].concat())
            .is_err()
    );
    let staged = run(&git, &dir, &["diff", "--cached", "--name-only"]);
    let before = snapshot(&dir);
    assert_eq!(
        adopt_vault(&git, &dir, &skeleton()),
        Err(SetupFailure::AdoptFailed)
    );
    assert_eq!(snapshot(&dir), before);
    assert_eq!(
        run(&git, &dir, &["diff", "--cached", "--name-only"]),
        staged
    );
    assert!(!run(&git, &dir, &["status", "--porcelain"]).contains("VAULT_RULES.md"));
}

#[test]
fn the_adopt_preview_lists_additions_and_kept_files_without_writing() {
    let (_root, dir) = obsidian();
    write(&dir, "templates/wiki-concept.md", "# 내 양식\n");
    let before = snapshot(&dir);
    let preview = adopt_preview(&dir, &skeleton()).unwrap();
    assert_eq!(preview.notes, 3);
    assert!(preview.add.contains(&"VAULT_RULES.md".to_string()));
    assert!(
        !preview
            .add
            .contains(&"templates/wiki-concept.md".to_string())
    );
    assert!(
        preview
            .kept
            .contains(&"templates/wiki-concept.md".to_string())
    );
    assert_eq!(snapshot(&dir), before);
    assert!(!dir.join(".git").exists());
}

#[test]
fn adopting_refuses_a_vault_and_a_failure_removes_only_what_it_added() {
    let git = git();
    let (root, dir) = obsidian();
    assert!(matches!(
        adopt_vault(&git, &dir, &root.path().join("no-skeleton")),
        Err(SetupFailure::NoSkeleton { .. })
    ));
    // 뼈대·사본을 다 쓴 뒤 git 에서 실패한다 — 더한 파일·폴더를 지워 처음 모습으로
    fs::write(dir.join(".git"), "gitdir: /nowhere\n").unwrap();
    write(&dir, ".gitignore", "secret/\n");
    let before = snapshot(&dir);
    let top = names(&dir);
    assert_eq!(
        adopt_vault(&git, &dir, &skeleton()),
        Err(SetupFailure::AdoptFailed)
    );
    assert_eq!(snapshot(&dir), before);
    assert_eq!(names(&dir), top);
    fs::remove_file(dir.join(".git")).unwrap();
    adopt_vault(&git, &dir, &skeleton()).unwrap();
    assert_eq!(
        adopt_vault(&git, &dir, &skeleton()),
        Err(SetupFailure::AlreadyVault)
    );
    assert!(
        adopt_preview(&dir, &skeleton()).is_none(),
        "a vault has nothing to adopt"
    );
}

// ---- 문서 기록 ----

fn history_repo(git: &Git) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    run(git, tmp.path(), &["init", "-q", "-b", "main"]);
    tmp
}

fn commit_as(git: &Git, dir: &Path, name: &str, email: &str, message: &str) -> String {
    run(git, dir, &["add", "-A"]);
    let (n, e) = (format!("user.name={name}"), format!("user.email={email}"));
    run(git, dir, &["-c", &n, "-c", &e, "commit", "-qm", message]);
    run(git, dir, &["rev-parse", "HEAD"])
}

fn kinds(git: &Git, dir: &Path, rel: &str) -> HashMap<String, DocVersionKind> {
    doc_history(git, dir, rel)
        .unwrap()
        .versions
        .into_iter()
        .map(|v| (v.rev, v.kind))
        .collect()
}

#[test]
fn a_file_moved_out_of_a_hidden_folder_does_not_give_its_hidden_versions() {
    let git = git();
    let v = history_repo(&git);
    let d = v.path();
    write(d, ".secret/a.md", "숨긴 글\n");
    let hidden = commit_as(&git, d, "tak", "tak@example.com", "edit: hidden");
    fs::create_dir(d.join("wiki")).unwrap();
    run(&git, d, &["mv", ".secret/a.md", "wiki/a.md"]);
    let moved = commit_as(&git, d, "tak", "tak@example.com", "edit: move");
    let revs: Vec<String> = doc_history(&git, d, "wiki/a.md")
        .unwrap()
        .versions
        .into_iter()
        .map(|v| v.rev)
        .collect();
    assert_eq!(revs, [moved.clone(), hidden.clone()]);
    assert_eq!(
        doc_at(&git, d, "wiki/a.md", &moved).unwrap().as_deref(),
        Some("숨긴 글\n")
    );
    assert_eq!(doc_at(&git, d, "wiki/a.md", &hidden).unwrap(), None);
}

#[test]
fn text_files_and_renamed_documents_keep_their_history() {
    let git = git();
    let v = history_repo(&git);
    let d = v.path();
    write(d, "outputs/report.html", "<p>처음</p>\n");
    let first = commit_as(
        &git,
        d,
        "2nd-brain",
        "vault@2nd-brain.local",
        "note: report",
    );
    write(d, "outputs/report.html", "<p>나중</p>\n");
    let last = commit_as(&git, d, "tak", "tak@example.com", "edit: report");
    let h = doc_history(&git, d, "outputs/report.html").unwrap();
    assert!(h.recorded);
    let got: Vec<(String, DocVersionKind)> =
        h.versions.into_iter().map(|v| (v.rev, v.kind)).collect();
    assert_eq!(
        got,
        [
            (last, DocVersionKind::Person),
            (first.clone(), DocVersionKind::Ai)
        ]
    );
    assert_eq!(
        doc_at(&git, d, "outputs/report.html", &first)
            .unwrap()
            .as_deref(),
        Some("<p>처음</p>\n")
    );

    write(d, "wiki/old.md", "처음\n");
    let old = commit_as(&git, d, "2nd-brain", "vault@2nd-brain.local", "edit: old");
    run(&git, d, &["mv", "wiki/old.md", "wiki/new.md"]);
    commit_as(&git, d, "2nd-brain", "vault@2nd-brain.local", "edit: new");
    write(d, "wiki/new.md", "나중\n");
    let newest = commit_as(&git, d, "2nd-brain", "vault@2nd-brain.local", "edit: new");
    let versions = doc_history(&git, d, "wiki/new.md").unwrap().versions;
    assert_eq!(versions.len(), 3);
    assert_eq!(
        (versions[0].rev.as_str(), versions[2].rev.as_str()),
        (newest.as_str(), old.as_str())
    );
    assert!(
        versions[0].date.len() > 10 && versions[0].date.as_bytes()[10] == b'T',
        "{}",
        versions[0].date
    );
    assert_eq!(
        doc_at(&git, d, "wiki/new.md", &old).unwrap().as_deref(),
        Some("처음\n")
    );
    assert_eq!(
        doc_at(&git, d, "wiki/new.md", &newest).unwrap().as_deref(),
        Some("나중\n")
    );
}

#[test]
fn versions_tell_ai_me_others_and_the_app_apart() {
    let git = git();
    let v = history_repo(&git);
    let d = v.path();
    write(d, "wiki/a.md", "1\n");
    let app = commit_as(&git, d, "2nd-brain", "vault@2nd-brain.local", "edit: a");
    run(&git, d, &["checkout", "-qb", "app/ingest-2026-10-02"]);
    write(d, "wiki/a.md", "2\n");
    let ingest = commit_as(&git, d, "tak", "tak@example.com", "wiki: ingest 2026-10-02");
    run(&git, d, &["checkout", "-q", "main"]);
    run(
        &git,
        d,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "merge",
            "--no-ff",
            "-q",
            "-m",
            "merge: app/ingest-2026-10-02",
            "app/ingest-2026-10-02",
        ],
    );
    write(d, "wiki/a.md", "3\n");
    let note = commit_as(
        &git,
        d,
        "alice",
        "7+alice@users.noreply.github.com",
        "note: a",
    );
    write(d, "wiki/a.md", "4\n");
    let mine = commit_as(
        &git,
        d,
        "alice",
        "7+alice@users.noreply.github.com",
        "edit: a",
    );
    write(d, "wiki/a.md", "5\n");
    let bob = commit_as(&git, d, "bob", "9+bob@users.noreply.github.com", "edit: a");
    write(d, "wiki/a.md", "6\n");
    let agent = commit_as(
        &git,
        d,
        "tak",
        "tak@example.com",
        "feat: ingest 1 clippings into wiki (a)",
    );
    write(d, "wiki/a.md", "7\n");
    let desktop = commit_as(
        &git,
        d,
        "2nd-brain Desktop",
        "vault@2nd-brain.local",
        "edit: a",
    );
    write(d, "wiki/a.md", "8\n");
    let eureka_other = commit_as(&git, d, "eureka-wiki", "someone@example.com", "edit: a");

    git.set_user(Some(GithubUser {
        login: "alice".into(),
        id: 7,
    }));
    let k = kinds(&git, d, "wiki/a.md");
    assert_eq!(k[&bob], DocVersionKind::Person);
    assert_eq!(k[&mine], DocVersionKind::Me);
    assert_eq!(k[&note], DocVersionKind::Ai);
    assert_eq!(k[&ingest], DocVersionKind::Ai);
    assert_eq!(k[&agent], DocVersionKind::Ai);
    assert_eq!(k[&app], DocVersionKind::App);
    assert_eq!(k[&desktop], DocVersionKind::App);
    assert_eq!(k[&eureka_other], DocVersionKind::Person);
    // 로그인하지 않았으면 "내가 고침" 으로 단정하지 않는다
    git.set_user(None);
    assert_eq!(kinds(&git, d, "wiki/a.md")[&mine], DocVersionKind::Person);
}

#[test]
fn commits_on_a_pending_work_branch_are_ai() {
    let git = git();
    let v = history_repo(&git);
    let d = v.path();
    write(d, "wiki/a.md", "1\n");
    commit_as(&git, d, "2nd-brain", "vault@2nd-brain.local", "edit: a");
    run(&git, d, &["checkout", "-qb", "app/ingest-2026-10-02"]);
    write(d, "wiki/a.md", "2\n");
    let ingest = commit_as(&git, d, "tak", "tak@example.com", "wiki: ingest");
    let first = doc_history(&git, d, "wiki/a.md")
        .unwrap()
        .versions
        .remove(0);
    assert_eq!((first.rev, first.kind), (ingest, DocVersionKind::Ai));
}

#[test]
fn unrecorded_documents_are_empty_and_other_versions_are_not_read() {
    let git = git();
    let v = history_repo(&git);
    let d = v.path();
    write(d, "wiki/a.md", "1\n");
    let a = commit_as(&git, d, "2nd-brain", "vault@2nd-brain.local", "edit: a");
    write(d, "wiki/b.md", "b\n");
    let b = doc_history(&git, d, "wiki/b.md").unwrap();
    assert!(b.recorded && b.versions.is_empty());
    assert_eq!(doc_at(&git, d, "wiki/b.md", &a).unwrap(), None);
    // git 이 무시하는 파일은 기록이 생기지 않는다 — "아직 없음" 과 가른다
    fs::write(d.join(".gitignore"), "private/\n").unwrap();
    write(d, "private/p.md", "p\n");
    let p = doc_history(&git, d, "private/p.md").unwrap();
    assert!(!p.recorded && p.versions.is_empty());
    // 화면이 보낸 rev 는 40자 sha 만 — HEAD·경로 붙인 값은 읽지 않는다
    assert_eq!(doc_at(&git, d, "wiki/a.md", "HEAD").unwrap(), None);
    assert_eq!(
        doc_at(&git, d, "wiki/a.md", &format!("{a}:wiki/a.md")).unwrap(),
        None
    );
    // git 없는 보관함
    let plain = tempfile::tempdir().unwrap();
    fs::write(plain.path().join("a.md"), "a\n").unwrap();
    let h = doc_history(&git, plain.path(), "a.md").unwrap();
    assert!(!h.recorded && h.versions.is_empty());
}
