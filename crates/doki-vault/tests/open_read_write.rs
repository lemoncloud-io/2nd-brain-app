//! 볼트 열기·읽기·쓰기·감시·`vault://` — Electron 판 vault-path·vault-service·wiki-service·vault-watcher·vault-protocol 테스트 사례(AC-11).
//! 저장소 준비도 번들 git 으로 한다. ui-hangul-ignore: 테스트 주석

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use doki_git::{Git, GitRuntime, GithubUser, host_target};
use doki_vault::{
    DocKind, EditLock, FileKind, INGEST_LOCK, MAX_BYTES, STREAM_CHUNK, TreeEntryKind, VaultChange,
    VaultChangeKind, VaultKind, WatchOpts, WriteError, WriteRefusal, ext_of, file_kind,
    is_streamed, is_text_file, mime_of, open_vault, read_doc, resolve_in_vault, serve, serve_first,
    sha256_hex, vault_kind_of, vault_tree, watch_vault, write_doc,
};

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../src-tauri/resources/git")
        .join(host_target());
    let tmp = std::env::temp_dir().join("doki-vault-test-empty.gitconfig");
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

/// 뼈대를 갖춘 full 보관함 + 첫 커밋
fn full_vault(git: &Git) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for d in ["wiki", "raw", "Clippings", "templates", "attachments"] {
        fs::create_dir_all(dir.join(d)).unwrap();
        fs::write(dir.join(d).join(".gitkeep"), "").unwrap();
    }
    fs::write(dir.join("VAULT_RULES.md"), "# rules\n").unwrap();
    fs::write(dir.join("wiki/INDEX.md"), "# 목차\n").unwrap();
    fs::write(dir.join("wiki/회의 기록.md"), "# 회의\n").unwrap();
    fs::write(dir.join("notes.txt"), "메모\n").unwrap();
    fs::write(dir.join(".gitignore"), "private/\n").unwrap();
    git.run(dir, &["init", "-q", "-b", "main"]).unwrap();
    commit_all(git, dir, "chore: create vault");
    tmp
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

fn log(git: &Git, dir: &Path) -> Vec<String> {
    git.run(dir, &["log", "--format=%s"])
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect()
}

fn refused(result: Result<doki_vault::WriteOk, WriteError>) -> WriteRefusal {
    match result {
        Err(WriteError::Refused(r)) => r,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn save(git: &Git, dir: &Path, rel: &str, text: &str) -> Result<doki_vault::WriteOk, WriteError> {
    let base = read_doc(dir, rel).map(|d| d.hash).unwrap_or_default();
    write_doc(git, dir, rel, text, &base, DocKind::Markdown, None)
}

// ---- 경로 ----

#[test]
fn resolve_in_vault_keeps_paths_inside_the_vault() {
    let tmp = tempfile::tempdir().unwrap();
    let vault = tmp.path().join("v");
    fs::create_dir_all(vault.join("wiki")).unwrap();
    fs::create_dir_all(vault.join(".git")).unwrap();
    fs::write(vault.join("wiki/한글.md"), "x").unwrap();
    let outside = tmp.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("secret.md"), "s").unwrap();

    assert!(
        resolve_in_vault(&vault, "wiki/한글.md").is_some(),
        "korean path"
    );
    assert!(
        resolve_in_vault(&vault, "../outside/secret.md").is_none(),
        "../"
    );
    assert!(
        resolve_in_vault(&vault, "/etc/passwd").is_none(),
        "absolute"
    );
    assert!(
        resolve_in_vault(&vault, "wiki/../.git/config").is_none(),
        ".git via .."
    );
    assert!(
        resolve_in_vault(&vault, ".GIT/config").is_none(),
        "case-insensitive .git"
    );
    assert!(resolve_in_vault(&vault, ".locks/x").is_none(), ".locks");
    assert!(
        resolve_in_vault(&vault, "wiki\\..\\x").is_none(),
        "backslash"
    );
    assert!(resolve_in_vault(&vault, "").is_none(), "empty");
    // 없는 파일도 볼트 안이면 — 가장 가까운 조상으로 본다
    assert!(resolve_in_vault(&vault, "wiki/new.md").is_some());
    assert!(resolve_in_vault(&vault, "a/b/c/new.md").is_some());
    // 글자로 접어 안으로 돌아오는 경로는 안이다
    assert_eq!(
        resolve_in_vault(&vault, "wiki/../wiki/한글.md"),
        Some(vault.join("wiki").join("한글.md"))
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, vault.join("link-out")).unwrap();
        assert!(
            resolve_in_vault(&vault, "link-out/secret.md").is_none(),
            "symlink escape"
        );
        std::os::unix::fs::symlink(vault.join(".git"), vault.join("g")).unwrap();
        assert!(
            resolve_in_vault(&vault, "g/config").is_none(),
            "symlink into .git"
        );
    }
}

// ---- 파일 종류 표(TS 와 같은 파일) ----

#[test]
fn file_types_match_the_shared_table() {
    let text = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/file-types.json"),
    )
    .unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let rows = v["rows"].as_array().unwrap();
    assert!(rows.len() >= 30);
    for row in rows {
        let name = row[0].as_str().unwrap();
        assert_eq!(ext_of(name), row[1].as_str().unwrap(), "ext {name}");
        assert_eq!(
            file_kind(name).as_str(),
            row[2].as_str().unwrap(),
            "kind {name}"
        );
        assert_eq!(mime_of(name), row[3].as_str(), "mime {name}");
        assert_eq!(is_text_file(name), row[4].as_bool().unwrap(), "text {name}");
        assert_eq!(
            is_streamed(name),
            row[5].as_bool().unwrap(),
            "streamed {name}"
        );
    }
    assert_eq!(file_kind("x.md"), FileKind::Markdown);
}

// ---- 열기 ----

#[test]
fn opening_tells_full_from_generic_and_rejects_non_folders() {
    let git = git();
    let full = full_vault(&git);
    assert_eq!(open_vault(full.path()), Ok(VaultKind::Full));
    assert!(
        full.path().join("purpose.md").exists(),
        "purpose.md seeded for full vaults"
    );

    // Clippings 만 빠졌으면 만들어 full 로
    fs::remove_dir_all(full.path().join("Clippings")).unwrap();
    assert_eq!(open_vault(full.path()), Ok(VaultKind::Full));
    assert!(full.path().join("Clippings").is_dir());

    // 아무 폴더 — generic, 아무것도 쓰지 않는다
    let generic = tempfile::tempdir().unwrap();
    fs::write(generic.path().join("note.md"), "n").unwrap();
    assert_eq!(open_vault(generic.path()), Ok(VaultKind::Generic));
    assert_eq!(
        fs::read_dir(generic.path()).unwrap().count(),
        1,
        "generic folder untouched"
    );
    assert_eq!(vault_kind_of(generic.path()), Some(VaultKind::Generic));

    let missing = open_vault(&generic.path().join("nope")).unwrap_err();
    assert!(missing.contains(&"wiki".to_string()));
    assert_eq!(vault_kind_of(&generic.path().join("note.md")), None);
}

// ---- 트리 ----

#[test]
fn the_tree_lists_folders_and_files_flat_without_hidden_entries() {
    let git = git();
    let v = full_vault(&git);
    fs::create_dir_all(v.path().join("node_modules/x")).unwrap();
    fs::write(v.path().join("wiki/그림.PNG"), "png").unwrap();
    let tree = vault_tree(v.path()).unwrap();
    let rels: Vec<&str> = tree.iter().map(|e| e.rel.as_str()).collect();
    assert!(rels.contains(&"wiki"));
    assert!(rels.contains(&"wiki/회의 기록.md"));
    assert!(
        !rels.iter().any(|r| r.starts_with(".git")
            || r.contains("node_modules")
            || r.ends_with(".gitkeep"))
    );
    let png = tree.iter().find(|e| e.rel == "wiki/그림.PNG").unwrap();
    assert_eq!(png.kind, TreeEntryKind::File);
    assert_eq!(png.ext, ".png");
    assert_eq!(png.size, 3.0);
    assert!(png.mtime_ms > 0.0);
    let dir = tree.iter().find(|e| e.rel == "wiki").unwrap();
    assert_eq!(
        (dir.kind, dir.ext.as_str(), dir.size),
        (TreeEntryKind::Dir, "", 0.0)
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("/etc", v.path().join("etc-link")).unwrap();
        let tree = vault_tree(v.path()).unwrap();
        assert!(
            !tree.iter().any(|e| e.rel.starts_with("etc-link")),
            "symlinks are not followed"
        );
    }
    assert!(vault_tree(&v.path().join("gone")).unwrap().is_empty());
}

// ---- 읽기·저장 ----

#[test]
fn reading_returns_text_and_hash_only_for_vault_markdown() {
    let git = git();
    let v = full_vault(&git);
    let doc = read_doc(v.path(), "wiki/회의 기록.md").unwrap();
    assert_eq!(doc.text, "# 회의\n");
    assert_eq!(doc.hash, sha256_hex("# 회의\n"));
    assert!(read_doc(v.path(), "notes.txt").is_none(), "md only");
    assert!(read_doc(v.path(), "wiki/../../x.md").is_none(), "outside");
    assert!(read_doc(v.path(), "wiki/none.md").is_none(), "missing");
}

#[test]
fn a_human_save_is_one_edit_commit_and_an_unchanged_save_is_none() {
    let git = git();
    let v = full_vault(&git);
    git.set_user(Some(GithubUser {
        login: "alice".into(),
        id: 7,
    }));
    let ok = save(&git, v.path(), "wiki/회의 기록.md", "# 회의\n\n새 줄\n").unwrap();
    assert_eq!(ok.hash, sha256_hex("# 회의\n\n새 줄\n"));
    assert!(ok.commit.is_some());
    assert_eq!(log(&git, v.path())[0], "edit: 회의 기록");
    assert_eq!(
        git.run(v.path(), &["log", "-1", "--format=%an"])
            .unwrap()
            .trim(),
        "alice"
    );
    // 커밋에는 그 문서만
    let files = git
        .run(v.path(), &["show", "--name-only", "--format=", "HEAD"])
        .unwrap();
    assert_eq!(files.trim(), "wiki/회의 기록.md");
    // 같은 내용 — 커밋 없음(중복 없음)
    let again = save(&git, v.path(), "wiki/회의 기록.md", "# 회의\n\n새 줄\n").unwrap();
    assert_eq!(again.commit, None);
    assert_eq!(log(&git, v.path()).len(), 2);
}

#[test]
fn attachments_the_text_embeds_ride_in_the_same_commit() {
    let git = git();
    let v = full_vault(&git);
    fs::write(v.path().join("attachments/그림 1.png"), "png").unwrap();
    fs::write(v.path().join("attachments/unused.png"), "png").unwrap();
    save(
        &git,
        v.path(),
        "wiki/INDEX.md",
        "# 목차\n![[attachments/그림 1.png]]\n![x](attachments/none.png)\n",
    )
    .unwrap();
    let files = git
        .run(v.path(), &["show", "--name-only", "--format=", "HEAD"])
        .unwrap();
    let mut files: Vec<&str> = files.lines().collect();
    files.sort_unstable();
    assert_eq!(files, ["attachments/그림 1.png", "wiki/INDEX.md"]);
}

#[test]
fn saves_are_refused_in_the_same_order_as_before() {
    let git = git();
    let v = full_vault(&git);
    let dir = v.path();
    let rel = "wiki/INDEX.md";
    let base = read_doc(dir, rel).unwrap().hash;
    let w = |rel: &str, kind, lock| write_doc(&git, dir, rel, "x", &base, kind, lock);

    assert_eq!(
        refused(w("../x.md", DocKind::Markdown, None)),
        WriteRefusal::BadPath
    );
    assert_eq!(
        refused(w(".git/config", DocKind::Markdown, None)),
        WriteRefusal::BadPath
    );
    assert_eq!(
        refused(w("notes.txt", DocKind::Markdown, None)),
        WriteRefusal::MdOnly
    );
    assert_eq!(refused(w(rel, DocKind::Text, None)), WriteRefusal::TextOnly);
    assert_eq!(
        refused(w(rel, DocKind::Markdown, Some(EditLock::Ingest))),
        WriteRefusal::Locked(EditLock::Ingest)
    );
    fs::create_dir_all(dir.join(".locks")).unwrap();
    fs::write(dir.join(INGEST_LOCK), "").unwrap();
    assert_eq!(
        refused(w(rel, DocKind::Markdown, None)),
        WriteRefusal::IngestBusy
    );
    fs::remove_file(dir.join(INGEST_LOCK)).unwrap();

    git.run(dir, &["checkout", "-q", "-b", "app/ingest-2026-11-30"])
        .unwrap();
    assert_eq!(
        refused(w(rel, DocKind::Markdown, None)),
        WriteRefusal::DraftPending
    );
    git.run(dir, &["checkout", "-q", "--detach"]).unwrap();
    assert_eq!(
        refused(w(rel, DocKind::Markdown, None)),
        WriteRefusal::TeamPending
    );
    git.run(dir, &["checkout", "-q", "main"]).unwrap();

    fs::write(
        dir.join(".git/MERGE_HEAD"),
        "0000000000000000000000000000000000000000\n",
    )
    .unwrap();
    assert_eq!(
        refused(w(rel, DocKind::Markdown, None)),
        WriteRefusal::MidMerge
    );
    fs::remove_file(dir.join(".git/MERGE_HEAD")).unwrap();

    assert_eq!(
        refused(w("wiki/none.md", DocKind::Markdown, None)),
        WriteRefusal::FileGone
    );
    fs::write(dir.join(rel), "someone else\n").unwrap();
    assert_eq!(
        refused(w(rel, DocKind::Markdown, None)),
        WriteRefusal::FileChanged
    );
    assert_eq!(
        fs::read_to_string(dir.join(rel)).unwrap(),
        "someone else\n",
        "not overwritten"
    );
    assert_eq!(log(&git, dir).len(), 1, "no commit from refusals");
}

#[test]
fn a_pending_conflict_blocks_the_save_before_the_file_is_written() {
    let git = git();
    let v = full_vault(&git);
    let dir = v.path();
    git.run(dir, &["checkout", "-q", "-b", "other"]).unwrap();
    fs::write(dir.join("wiki/INDEX.md"), "other\n").unwrap();
    commit_all(&git, dir, "other");
    git.run(dir, &["checkout", "-q", "main"]).unwrap();
    fs::write(dir.join("wiki/INDEX.md"), "mine\n").unwrap();
    commit_all(&git, dir, "mine");
    let merged = git.run(
        dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "merge",
            "other",
        ],
    );
    assert!(merged.is_err(), "conflict expected");
    let disk = fs::read_to_string(dir.join("wiki/회의 기록.md")).unwrap();
    let r = write_doc(
        &git,
        dir,
        "wiki/회의 기록.md",
        "x",
        &sha256_hex(&disk),
        DocKind::Markdown,
        None,
    );
    assert_eq!(refused(r), WriteRefusal::ConflictPending);
    assert_eq!(
        fs::read_to_string(dir.join("wiki/회의 기록.md")).unwrap(),
        disk
    );
}

#[test]
fn ignored_files_generic_folders_and_plain_folders_save_without_a_commit() {
    let git = git();
    let v = full_vault(&git);
    fs::create_dir_all(v.path().join("private")).unwrap();
    fs::write(v.path().join("private/오늘.md"), "a\n").unwrap();
    let ok = save(&git, v.path(), "private/오늘.md", "b\n").unwrap();
    assert_eq!(ok.commit, None);
    assert_eq!(
        fs::read_to_string(v.path().join("private/오늘.md")).unwrap(),
        "b\n"
    );
    assert_eq!(log(&git, v.path()).len(), 1);

    // generic 폴더(남의 git 기록) — 앱 명의 커밋을 남기지 않는다
    let generic = tempfile::tempdir().unwrap();
    fs::write(generic.path().join("note.md"), "a\n").unwrap();
    git.run(generic.path(), &["init", "-q", "-b", "main"])
        .unwrap();
    commit_all(&git, generic.path(), "theirs");
    assert!(
        save(&git, generic.path(), "note.md", "b\n")
            .unwrap()
            .commit
            .is_none()
    );
    assert_eq!(log(&git, generic.path()), ["theirs"]);

    // git 기록 없는 폴더
    let plain = tempfile::tempdir().unwrap();
    fs::write(plain.path().join("note.md"), "a\n").unwrap();
    assert!(
        save(&git, plain.path(), "note.md", "b\n")
            .unwrap()
            .commit
            .is_none()
    );
}

#[test]
fn text_files_save_with_an_edit_commit_named_after_the_file() {
    let git = git();
    let v = full_vault(&git);
    let disk = fs::read_to_string(v.path().join("notes.txt")).unwrap();
    let ok = write_doc(
        &git,
        v.path(),
        "notes.txt",
        "새 메모\n",
        &sha256_hex(&disk),
        DocKind::Text,
        None,
    )
    .unwrap();
    assert!(ok.commit.is_some());
    assert_eq!(log(&git, v.path())[0], "edit: notes");
    // 이름은 옛 판처럼 마지막 확장자만 뗀다 — `a.b.txt` → `a.b` (`.txt`·`a.` 는 글자 파일이 아니라 저장 전에 거절)
    fs::write(v.path().join("a.b.txt"), "1\n").unwrap();
    commit_all(&git, v.path(), "chore: seed");
    write_doc(
        &git,
        v.path(),
        "a.b.txt",
        "2\n",
        &sha256_hex("1\n"),
        DocKind::Text,
        None,
    )
    .unwrap();
    assert_eq!(log(&git, v.path())[0], "edit: a.b");
}

/// FIFO 는 열면 쓰는 쪽이 올 때까지 선다 — 서빙·읽기가 멈추지 않고 "없음" 으로 끝나야 한다
#[cfg(unix)]
#[test]
fn fifos_are_not_served_or_read() {
    let v = protocol_vault();
    let d = v.path().to_path_buf();
    for name in ["wiki/pipe.md", "wiki/pipe.png"] {
        let made = std::process::Command::new("mkfifo")
            .arg(d.join(name))
            .status()
            .unwrap();
        assert!(made.success());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let served = serve(&d, "/wiki/pipe.png", "", None).status;
        let read = read_doc(&d, "wiki/pipe.md").is_none();
        let _ = tx.send((served, read));
    });
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(3))
            .expect("did not block"),
        (404, true)
    );
}

#[test]
fn folders_named_like_documents_are_not_documents() {
    let git = git();
    let v = full_vault(&git);
    fs::create_dir_all(v.path().join("wiki/폴더.md")).unwrap();
    assert!(read_doc(v.path(), "wiki/폴더.md").is_none());
    assert_eq!(
        refused(save(&git, v.path(), "wiki/폴더.md", "x")),
        WriteRefusal::FileGone
    );
}

// ---- vault:// ----

fn protocol_vault() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::create_dir_all(d.join("wiki")).unwrap();
    fs::write(d.join("wiki/a.md"), "# A").unwrap();
    fs::write(d.join("wiki/p.png"), [0x89, b'P', b'N', b'G']).unwrap();
    fs::write(d.join("page.html"), "<script>1</script>").unwrap();
    fs::write(d.join("run.sh"), "echo hi").unwrap();
    fs::write(d.join("x.exe"), "MZ").unwrap();
    fs::write(d.join("t.base"), "views: []").unwrap();
    fs::write(d.join("clip.mp4"), (0u8..100).collect::<Vec<_>>()).unwrap();
    fs::write(d.join("empty.mp3"), "").unwrap();
    fs::write(d.join("그림 #1.png"), "png").unwrap();
    fs::write(
        d.join("wiki/s.svg"),
        "<svg xmlns='http://www.w3.org/2000/svg'><script>1</script></svg>",
    )
    .unwrap();
    fs::create_dir_all(d.join("folder.md")).unwrap();
    tmp
}

#[test]
fn vault_protocol_serves_allowed_types_inside_the_vault() {
    let v = protocol_vault();
    let d = v.path();
    let md = serve(d, "/wiki/a.md", "", None);
    assert_eq!(
        (md.status, md.header("content-type")),
        (200, Some("text/markdown; charset=utf-8"))
    );
    assert_eq!(md.body, b"# A");
    let png = serve(d, "/wiki/p.png", "", None);
    assert_eq!(png.header("content-type"), Some("image/png"));
    // 퍼센트 인코딩된 한글·# 이름
    let enc = serve(d, "/%EA%B7%B8%EB%A6%BC%20%231.png", "", None);
    assert_eq!(enc.status, 200);
    // html 은 글자, ?page 면 갇힌 페이지
    let html = serve(d, "/page.html", "", None);
    assert_eq!(
        html.header("content-type"),
        Some("text/plain; charset=utf-8")
    );
    let page = serve(d, "/page.html", "page", None);
    assert_eq!(
        page.header("content-type"),
        Some("text/html; charset=utf-8")
    );
    let csp = page.header("content-security-policy").unwrap();
    assert!(csp.starts_with("sandbox allow-scripts") && csp.contains("connect-src 'none'"));
    assert_eq!(
        serve(d, "/wiki/a.md", "page", None).header("content-security-policy"),
        None
    );
    assert_eq!(
        serve(d, "/run.sh", "", None).header("content-type"),
        Some("text/plain; charset=utf-8")
    );
    assert_eq!(serve(d, "/x.exe", "", None).status, 403);
    assert_eq!(
        serve(d, "/t.base", "", None).status,
        403,
        ".base goes over IPC"
    );
    let missing = serve(d, "/wiki/none.md", "", None);
    assert_eq!(missing.status, 404);
    // CORS 는 앱 셸이 요청 출처를 보고 단다 — 여기서 `*` 로 열지 않는다
    for res in [&md, &png, &missing, &serve(d, "/x.exe", "", None)] {
        assert_eq!(res.header("access-control-allow-origin"), None);
    }
    assert_eq!(md.header("x-content-type-options"), Some("nosniff"));
    // svg 를 주소로 바로 열어도 스크립트가 돌지 않는다
    let svg = serve(d, "/wiki/s.svg", "", None);
    assert_eq!(
        (svg.status, svg.header("content-type")),
        (200, Some("image/svg+xml"))
    );
    assert_eq!(
        svg.header("content-security-policy"),
        Some(doki_vault::SVG_CSP)
    );
    assert!(
        doki_vault::SVG_CSP.starts_with("sandbox;")
            && doki_vault::SVG_CSP.contains("default-src 'none'")
    );
    // 이름만 파일 같은 폴더는 없는 것
    assert_eq!(serve(d, "/folder.md", "", None).status, 404);
    assert_eq!(serve(d, "/../etc/passwd", "", None).status, 403);
    assert_eq!(serve(d, "/%2E%2E/%2E%2E/etc/passwd", "", None).status, 403);
    assert_eq!(serve(d, "/.git/config", "", None).status, 403);
    // ?preview 는 변환 슬라이스까지 막는다
    assert_eq!(serve(d, "/wiki/a.md", "preview", None).status, 403);
}

#[test]
fn vault_protocol_caps_whole_reads_and_streams_media_in_ranges() {
    let v = protocol_vault();
    let d = v.path();
    let big = fs::File::create(d.join("big.png")).unwrap();
    big.set_len(MAX_BYTES + 1).unwrap();
    assert_eq!(serve(d, "/big.png", "", None).status, 403);
    let huge = fs::File::create(d.join("huge.mp4")).unwrap();
    huge.set_len(MAX_BYTES + 1).unwrap();
    let first = serve(d, "/huge.mp4", "", None);
    assert_eq!(
        first.status, 206,
        "big media without Range gets the first span"
    );
    assert_eq!(first.body.len() as u64, STREAM_CHUNK);
    assert_eq!(
        first.header("content-range").unwrap(),
        format!("bytes 0-{}/{}", STREAM_CHUNK - 1, MAX_BYTES + 1)
    );
    let open = serve(d, "/huge.mp4", "", Some("bytes=0-"));
    assert_eq!(open.body.len() as u64, STREAM_CHUNK, "open range capped");

    let r = serve(d, "/clip.mp4", "", Some("bytes=10-19"));
    assert_eq!(
        (r.status, r.body.clone()),
        (206, (10u8..20).collect::<Vec<_>>())
    );
    assert_eq!(r.header("content-range"), Some("bytes 10-19/100"));
    assert_eq!(r.header("content-length"), Some("10"));
    assert_eq!(
        serve(d, "/clip.mp4", "", Some("bytes=90-")).body,
        (90u8..100).collect::<Vec<_>>()
    );
    assert_eq!(
        serve(d, "/clip.mp4", "", Some("bytes=-5")).body,
        (95u8..100).collect::<Vec<_>>()
    );
    let whole = serve(d, "/clip.mp4", "", Some("bytes=abc"));
    assert_eq!((whole.status, whole.body.len()), (200, 100));
    let out = serve(d, "/clip.mp4", "", Some("bytes=200-300"));
    assert_eq!(
        (out.status, out.header("content-range")),
        (416, Some("bytes */100"))
    );
    assert_eq!(serve(d, "/empty.mp3", "", Some("bytes=-5")).status, 416);
    assert_eq!(
        serve(d, "/../x.mp4", "", Some("bytes=0-1")).status,
        403,
        "path check first"
    );
}

#[test]
fn vault_protocol_looks_through_vaults_in_order() {
    let a = protocol_vault();
    let b = tempfile::tempdir().unwrap();
    fs::write(b.path().join("only-b.md"), "B").unwrap();
    let vaults = vec![a.path().to_path_buf(), b.path().to_path_buf()];
    assert_eq!(serve_first(&vaults, "/only-b.md", "", None).body, b"B");
    assert_eq!(serve_first(&vaults, "/wiki/a.md", "", None).body, b"# A");
    assert_eq!(serve_first(&vaults, "/none.md", "", None).status, 404);
    assert_eq!(serve_first(&vaults, "/../x.md", "", None).status, 403);
}

// ---- 감시 ----

type Batches = Arc<Mutex<Vec<Vec<String>>>>;

/// `wiki:changes` 묶음 — 같은 창의 `wiki:changed`(Batches) 직전에 쌓인다
type Kinds = Arc<Mutex<Vec<Vec<VaultChange>>>>;

fn watched(
    dir: &Path,
    held: Arc<Mutex<bool>>,
) -> (doki_vault::VaultWatcher, Batches, Arc<Mutex<u32>>, Kinds) {
    let batches: Batches = Arc::default();
    let kinds: Kinds = Arc::default();
    let errors = Arc::new(Mutex::new(0u32));
    let (b, k, e) = (batches.clone(), kinds.clone(), errors.clone());
    let w = watch_vault(
        dir,
        WatchOpts {
            debounce: Duration::from_millis(300),
            on_change: Box::new(move |rels| b.lock().unwrap().push(rels)),
            on_changes: Box::new(move |c| k.lock().unwrap().push(c)),
            on_error: Box::new(move || *e.lock().unwrap() += 1),
            is_held: Box::new(move || *held.lock().unwrap()),
        },
    );
    // FSEvents 가 자리를 잡을 때까지
    std::thread::sleep(Duration::from_millis(300));
    (w, batches, errors, kinds)
}

fn wait_for(cond: impl Fn() -> bool, secs: u64) -> bool {
    let until = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < until {
        if cond() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    cond()
}

#[test]
fn watcher_batches_writes_ignores_git_internals_and_marks_commits() {
    let git = git();
    let v = full_vault(&git);
    let dir = v.path();
    let (_w, batches, _, _) = watched(dir, Arc::default());
    for i in 0..3 {
        fs::write(dir.join("wiki/INDEX.md"), format!("{i}")).unwrap();
        std::thread::sleep(Duration::from_millis(30));
    }
    fs::create_dir_all(dir.join("새 폴더")).unwrap();
    assert!(wait_for(|| !batches.lock().unwrap().is_empty(), 5));
    std::thread::sleep(Duration::from_millis(500));
    {
        let got = batches.lock().unwrap();
        assert_eq!(got.len(), 1, "debounced into one batch: {got:?}");
        assert!(got[0].contains(&"wiki/INDEX.md".to_string()));
        assert!(
            got[0].contains(&"새 폴더".to_string()),
            "folders made outside too"
        );
    }
    batches.lock().unwrap().clear();

    // .git 안 변경만 — 알리지 않는다
    fs::write(dir.join(".git/description"), "x").unwrap();
    std::thread::sleep(Duration::from_millis(900));
    assert!(
        batches.lock().unwrap().is_empty(),
        ".git changes are ignored"
    );

    // 커밋 — 빈 묶음(전부 다시 보라)
    git.run(
        dir,
        &[
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "x",
            "--author",
            "t <t@t>",
        ],
    )
    .or_else(|_| {
        git.run(
            dir,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "x",
            ],
        )
    })
    .unwrap();
    assert!(
        wait_for(|| batches.lock().unwrap().iter().any(Vec::is_empty), 5),
        "commit gives an empty batch"
    );
}

#[test]
fn watcher_holds_changes_until_release() {
    let git = git();
    let v = full_vault(&git);
    let held = Arc::new(Mutex::new(true));
    let (w, batches, _, _) = watched(v.path(), held.clone());
    fs::write(v.path().join("wiki/INDEX.md"), "held").unwrap();
    std::thread::sleep(Duration::from_millis(900));
    assert!(batches.lock().unwrap().is_empty(), "nothing while held");
    *held.lock().unwrap() = false;
    w.release();
    assert!(wait_for(|| batches.lock().unwrap().len() == 1, 3));
    assert!(batches.lock().unwrap()[0].contains(&"wiki/INDEX.md".to_string()));
}

#[test]
fn watcher_reports_a_deleted_vault_once_without_panicking() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("v");
    fs::create_dir_all(dir.join("wiki")).unwrap();
    let (_w, _, errors, _) = watched(&dir, Arc::default());
    fs::remove_dir_all(&dir).unwrap();
    assert!(
        wait_for(|| *errors.lock().unwrap() >= 1, 8),
        "onError after the vault is deleted"
    );
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(*errors.lock().unwrap(), 1);
    // 이미 없는 폴더를 감시해도 던지지 않고 알린다
    let (w2, _, errors2, _) = watched(&tmp.path().join("never"), Arc::default());
    assert!(wait_for(|| *errors2.lock().unwrap() == 1, 3));
    assert!(
        wait_for(|| !w2.is_alive(), 3),
        "a watcher that never started is dead"
    );
}

#[test]
fn a_watcher_is_dead_after_its_vault_is_deleted() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("v");
    fs::create_dir_all(dir.join("wiki")).unwrap();
    let (w, _, _, _) = watched(&dir, Arc::default());
    assert!(w.is_alive());
    fs::remove_dir_all(&dir).unwrap();
    assert!(
        wait_for(|| !w.is_alive(), 8),
        "the app re-watches a recreated folder"
    );
}

// ---- 감시: 바뀐 종류(`wiki:changes`) ----

/// 이미 일어난 변경의 알림을 흘려보낸다 — 감시 직전에 만든 파일의 늦은 이벤트(FSEvents)가 다음 조작의 묶음에 섞이지 않게.
/// 이벤트는 일어난 순서로 오므로 표식 파일이 `wiki:changed` 에 오면 그 앞의 변경은 이미 지나갔다
/// 커밋이 낀 창은 경로 없이 빈 묶음으로 나가 표식을 삼킨다(감시 직전에 쓴 `.git/logs/HEAD` 의 늦은 신호) — 그러면 표식을 다시 쓴다
fn drain(dir: &Path, batches: &Batches, kinds: &Kinds) {
    let marked = || changed(batches).contains("ready.md");
    for round in 0..3 {
        batches.lock().unwrap().clear();
        fs::write(dir.join("ready.md"), round.to_string()).unwrap();
        let swallowed = || batches.lock().unwrap().iter().any(Vec::is_empty);
        if wait_for(|| marked() || swallowed(), 5) && marked() {
            break;
        }
    }
    assert!(marked(), "the marker reaches wiki:changed");
    batches.lock().unwrap().clear();
    kinds.lock().unwrap().clear();
}

/// 지금까지 온 `wiki:changed` 경로(묶음 순서·중복은 합친다)
fn changed(batches: &Batches) -> std::collections::BTreeSet<String> {
    batches.lock().unwrap().iter().flatten().cloned().collect()
}

fn set(items: &[&str]) -> std::collections::BTreeSet<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// `act` 를 하고 `path` 가 `wiki:changed` 에 오면 `wiki:changes` 에서 그 경로의 마지막 (종류, 폴더인가)를 돌려준다.
/// `wiki:changes` 는 같은 창의 `wiki:changed` 직전에 나가므로 그때 이미 쌓여 있다 — 종류 알림에 없으면 None
fn observe(
    batches: &Batches,
    kinds: &Kinds,
    act: impl FnOnce(),
    path: &str,
) -> Option<(VaultChangeKind, Option<bool>)> {
    batches.lock().unwrap().clear();
    kinds.lock().unwrap().clear();
    act();
    assert!(
        wait_for(|| changed(batches).contains(path), 5),
        "{path} reaches wiki:changed"
    );
    kinds
        .lock()
        .unwrap()
        .iter()
        .flatten()
        .filter(|c| c.path == path)
        .map(|c| (c.kind, c.is_dir))
        .next_back()
}

#[test]
fn reports_create_modify_delete_for_files_and_dirs() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    fs::write(dir.join("b.md"), "b").unwrap();
    fs::write(dir.join("c.md"), "c").unwrap();
    fs::create_dir(dir.join("e")).unwrap();
    let (_w, batches, _, kinds) = watched(&dir, Arc::default());
    drain(&dir, &batches, &kinds);
    let see = |act: &dyn Fn(), path| observe(&batches, &kinds, act, path);
    let file = Some(false);
    let folder = Some(true);
    let got = see(&|| fs::write(dir.join("a.md"), "a").unwrap(), "a.md");
    assert_eq!(got, Some((VaultChangeKind::Created, file)));
    let got = see(&|| fs::write(dir.join("b.md"), "b2").unwrap(), "b.md");
    assert_eq!(got, Some((VaultChangeKind::Modified, file)));
    let got = see(&|| fs::remove_file(dir.join("c.md")).unwrap(), "c.md");
    assert_eq!(got, Some((VaultChangeKind::Removed, file)));
    let got = see(&|| fs::create_dir(dir.join("d")).unwrap(), "d");
    assert_eq!(got, Some((VaultChangeKind::Created, folder)));
    let got = see(&|| fs::remove_dir(dir.join("e")).unwrap(), "e");
    assert_eq!(got, Some((VaultChangeKind::Removed, folder)));
}

#[test]
fn overlapping_events_collapse_per_path() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    fs::write(dir.join("m.md"), "m").unwrap();
    fs::write(dir.join("r.md"), "r").unwrap();
    let (_w, batches, _, kinds) = watched(&dir, Arc::default());
    drain(&dir, &batches, &kinds);
    let see = |act: &dyn Fn(), path| observe(&batches, &kinds, act, path);
    // 생성 뒤 수정 → 생성
    let n = dir.join("n.md");
    let got = see(
        &|| {
            fs::write(&n, "1").unwrap();
            fs::write(&n, "2").unwrap();
        },
        "n.md",
    );
    assert_eq!(got, Some((VaultChangeKind::Created, Some(false))));
    // 생성 뒤 삭제 → 알리지 않는다(구독자는 본 적 없는 파일)
    let t = dir.join("t.md");
    let got = see(
        &|| {
            fs::write(&t, "1").unwrap();
            fs::remove_file(&t).unwrap();
        },
        "t.md",
    );
    assert_eq!(got, None);
    // 수정 뒤 삭제 → 삭제
    let m = dir.join("m.md");
    let got = see(
        &|| {
            fs::write(&m, "2").unwrap();
            fs::remove_file(&m).unwrap();
        },
        "m.md",
    );
    assert_eq!(got, Some((VaultChangeKind::Removed, Some(false))));
    // 삭제 뒤 같은 이름으로 다시 생성(저장 도구의 덮어쓰기) → 수정
    let r = dir.join("r.md");
    let got = see(
        &|| {
            fs::remove_file(&r).unwrap();
            fs::write(&r, "2").unwrap();
        },
        "r.md",
    );
    assert_eq!(got, Some((VaultChangeKind::Modified, Some(false))));
}

#[test]
fn rename_reports_old_removed_and_new_present() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    fs::write(dir.join("old.md"), "x").unwrap();
    let (_w, batches, _, kinds) = watched(&dir, Arc::default());
    drain(&dir, &batches, &kinds);
    let got = observe(
        &batches,
        &kinds,
        || fs::rename(dir.join("old.md"), dir.join("new.md")).unwrap(),
        "new.md",
    );
    // 새 경로는 이 볼트에 없던 이름이다 — 탄생 시각이 감시 전(옛 파일)이어도 생성
    assert_eq!(got, Some((VaultChangeKind::Created, Some(false))));
    // 옛 경로는 macOS(FSEvents)가 새 경로만 알리는 때가 있어 오면 삭제여야 한다고만 본다
    let old = kinds
        .lock()
        .unwrap()
        .iter()
        .flatten()
        .find(|c| c.path == "old.md")
        .map(|c| c.kind);
    assert!(matches!(old, None | Some(VaultChangeKind::Removed)));
}

#[test]
fn changed_still_reports_a_path_created_then_removed_in_one_window() {
    // main 은 이 경로를 알렸다 — `wiki:changed` 는 종류 판정과 무관하게 그대로 알려야 한다
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let (_w, batches, _, kinds) = watched(&dir, Arc::default());
    drain(&dir, &batches, &kinds);
    let t = dir.join("t.md");
    let got = observe(
        &batches,
        &kinds,
        || {
            fs::write(&t, "1").unwrap();
            fs::remove_file(&t).unwrap();
        },
        "t.md",
    );
    assert_eq!(changed(&batches), set(&["t.md"]));
    // 구독자가 본 적 없는 파일이라 종류 알림에서는 빠진다 — 종류가 하나도 안 남아도 `wiki:changed` 는 나간다
    assert_eq!(got, None);
}

#[test]
fn changed_reports_the_same_paths_for_create_modify_delete() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    fs::write(dir.join("b.md"), "b").unwrap();
    fs::write(dir.join("c.md"), "c").unwrap();
    let (_w, batches, _, kinds) = watched(&dir, Arc::default());
    drain(&dir, &batches, &kinds);
    let paths_after = |act: &dyn Fn(), path| {
        observe(&batches, &kinds, act, path);
        changed(&batches)
    };
    assert_eq!(
        paths_after(&|| fs::write(dir.join("a.md"), "a").unwrap(), "a.md"),
        set(&["a.md"])
    );
    assert_eq!(
        paths_after(&|| fs::write(dir.join("b.md"), "b2").unwrap(), "b.md"),
        set(&["b.md"])
    );
    assert_eq!(
        paths_after(&|| fs::remove_file(dir.join("c.md")).unwrap(), "c.md"),
        set(&["c.md"])
    );
}

#[test]
fn create_remove_create_is_reported_as_created() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let (_w, batches, _, kinds) = watched(&dir, Arc::default());
    drain(&dir, &batches, &kinds);
    let n = dir.join("n.md");
    let got = observe(
        &batches,
        &kinds,
        || {
            fs::write(&n, "1").unwrap();
            fs::remove_file(&n).unwrap();
            fs::write(&n, "2").unwrap();
        },
        "n.md",
    );
    assert_eq!(got, Some((VaultChangeKind::Created, Some(false))));
}

#[test]
fn kinds_stay_true_for_a_file_made_in_a_commit_window() {
    // 위키화·확정은 hold 중에 파일을 쓰고 커밋한다 — 그 창은 빈 묶음(전부 다시 보라)으로 나가도,
    // 거기서 생긴 파일의 뒤이은 수정·삭제는 제 종류로 나가야 한다
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    fs::create_dir_all(dir.join(".git/logs")).unwrap();
    fs::write(dir.join(".git/logs/HEAD"), "0\n").unwrap();
    let held = Arc::new(Mutex::new(false));
    let (w, batches, _, kinds) = watched(&dir, held.clone());
    drain(&dir, &batches, &kinds);
    *held.lock().unwrap() = true;
    fs::write(dir.join("p.md"), "x").unwrap();
    fs::write(dir.join(".git/logs/HEAD"), "0\n1\n").unwrap();
    // 일이 도는 동안(hold) 이벤트가 쌓인다
    std::thread::sleep(Duration::from_millis(600));
    *held.lock().unwrap() = false;
    w.release();
    assert!(
        wait_for(|| batches.lock().unwrap().iter().any(Vec::is_empty), 5),
        "commit gives an empty batch"
    );
    assert!(kinds.lock().unwrap().iter().all(Vec::is_empty));
    let see = |act: &dyn Fn()| observe(&batches, &kinds, act, "p.md");
    let got = see(&|| fs::write(dir.join("p.md"), "y").unwrap());
    assert_eq!(got, Some((VaultChangeKind::Modified, Some(false))));
    let got = see(&|| fs::remove_file(dir.join("p.md")).unwrap());
    assert_eq!(got, Some((VaultChangeKind::Removed, Some(false))));
}

#[test]
fn a_file_made_again_under_a_folder_moved_out_is_created() {
    // 폴더째 볼트 밖으로 옮기면 자식 경로의 알림은 오지 않는다 — 같은 이름을 새로 만들면 생성이어야 한다.
    // 탄생 시각이 옛 파일(`cp -p`·압축 풀기)이면 탄생 시각으로는 훑기 항목과 가를 수 없다 — 사라진 폴더의 하위 항목을 잊어야 맞다.
    // (macOS 는 수정 시각을 과거로 돌리면 탄생 시각도 따라 내려간다. Windows 는 탄생 시각이 그대로라 이 시험이 그 경우를 못 만든다)
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap().join("v");
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(dir.join("sub/x.md"), "x").unwrap();
    let (_w, batches, _, kinds) = watched(&dir, Arc::default());
    drain(&dir, &batches, &kinds);
    let out = tmp.path().canonicalize().unwrap().join("out");
    let got = observe(
        &batches,
        &kinds,
        || fs::rename(dir.join("sub"), &out).unwrap(),
        "sub",
    );
    assert_eq!(got.map(|g| g.0), Some(VaultChangeKind::Removed));
    let got = observe(
        &batches,
        &kinds,
        || {
            fs::create_dir(dir.join("sub")).unwrap();
            fs::write(dir.join("sub/x.md"), "new").unwrap();
            backdate(&dir.join("sub/x.md"));
        },
        "sub/x.md",
    );
    assert_eq!(got, Some((VaultChangeKind::Created, Some(false))));
}

#[test]
fn files_made_while_the_watcher_scans_are_reported_as_created() {
    // 감시 시작은 OS 감시를 건 뒤 바로 돌아오고 볼트 훑기는 감시 스레드에서 돈다 — 훑는 동안 만든 파일은
    // `wiki:changed` 에 오고, 훑기에 함께 잡혀도 생성으로 나가야 한다
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    for i in 0..3000 {
        let folder = dir.join(format!("f{}", i % 10));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(format!("n{i}.md")), "x").unwrap();
    }
    let batches: Batches = Arc::default();
    let kinds: Kinds = Arc::default();
    let (b, k) = (batches.clone(), kinds.clone());
    let _w = watch_vault(
        &dir,
        WatchOpts {
            debounce: Duration::from_millis(300),
            on_change: Box::new(move |rels| b.lock().unwrap().push(rels)),
            on_changes: Box::new(move |c| k.lock().unwrap().push(c)),
            on_error: Box::new(|| {}),
            is_held: Box::new(|| false),
        },
    );
    let made: Vec<String> = (0..10).map(|i| format!("f{i}/new.md")).collect();
    for rel in &made {
        fs::write(dir.join(rel), "new").unwrap();
    }
    assert!(
        wait_for(|| made.iter().all(|m| changed(&batches).contains(m)), 10),
        "{:?}",
        changed(&batches)
    );
    let got = kinds.lock().unwrap();
    for rel in &made {
        let kind = got.iter().flatten().rfind(|c| &c.path == rel);
        assert_eq!(
            kind.map(|c| c.kind),
            Some(VaultChangeKind::Created),
            "{rel}"
        );
    }
}

/// 수정 시각을 2020년으로 돌린다 — `cp -p`·압축 풀기처럼 옛 시각을 가진 파일(macOS 는 탄생 시각도 함께 내려간다)
fn backdate(path: &Path) {
    let old = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_577_836_800);
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(old)
        .unwrap();
}

#[test]
fn a_new_path_with_an_old_timestamp_is_created() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let (_w, batches, _, kinds) = watched(&dir, Arc::default());
    drain(&dir, &batches, &kinds);
    let c = dir.join("copied.md");
    let got = observe(
        &batches,
        &kinds,
        || {
            fs::write(&c, "x").unwrap();
            backdate(&c);
        },
        "copied.md",
    );
    assert_eq!(got, Some((VaultChangeKind::Created, Some(false))));
}

#[test]
fn removing_a_folder_reports_the_folder_and_its_files_removed() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    fs::create_dir(dir.join("d")).unwrap();
    fs::write(dir.join("d/a.md"), "a").unwrap();
    let (_w, batches, _, kinds) = watched(&dir, Arc::default());
    drain(&dir, &batches, &kinds);
    // 감시 중에 생긴 파일도 하나
    observe(
        &batches,
        &kinds,
        || fs::write(dir.join("d/b.md"), "b").unwrap(),
        "d/b.md",
    );
    observe(
        &batches,
        &kinds,
        || fs::remove_dir_all(dir.join("d")).unwrap(),
        "d",
    );
    assert!(wait_for(
        || changed(&batches).is_superset(&set(&["d", "d/a.md", "d/b.md"])),
        5
    ));
    let got: Vec<(String, VaultChangeKind)> = kinds
        .lock()
        .unwrap()
        .iter()
        .flatten()
        .map(|c| (c.path.clone(), c.kind))
        .collect();
    for path in ["d", "d/a.md", "d/b.md"] {
        assert!(
            got.contains(&(path.to_string(), VaultChangeKind::Removed)),
            "{path}: {got:?}"
        );
    }
}

#[test]
fn a_file_made_right_before_the_watch_is_modified_when_edited() {
    // 볼트를 열며 파일을 만든 직후 감시를 거는 흐름 — 그 파일을 고치면 생성이 아니라 수정이다
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    fs::write(dir.join("p.md"), "1").unwrap();
    let (_w, batches, _, kinds) = watched(&dir, Arc::default());
    fs::write(dir.join("p.md"), "2").unwrap();
    assert!(wait_for(|| changed(&batches).contains("p.md"), 10));
    // 늦게 온 신호까지 다 지나가게
    drain(&dir, &batches, &Kinds::default());
    let got: Vec<VaultChangeKind> = kinds
        .lock()
        .unwrap()
        .iter()
        .flatten()
        .filter(|c| c.path == "p.md")
        .map(|c| c.kind)
        .collect();
    assert!(
        !got.is_empty() && got.iter().all(|k| *k == VaultChangeKind::Modified),
        "{got:?}"
    );
}
