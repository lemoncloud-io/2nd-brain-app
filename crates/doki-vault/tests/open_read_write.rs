//! 볼트 열기·읽기·쓰기·감시·`vault://` — Electron 판 vault-path·vault-service·wiki-service·vault-watcher·vault-protocol 테스트 사례(AC-11).
//! 저장소 준비도 번들 git 으로 한다. ui-hangul-ignore: 테스트 주석

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use doki_git::{Git, GitRuntime, GithubUser, host_target};
use doki_vault::{
    DocKind, EditLock, FileKind, INGEST_LOCK, MAX_BYTES, STREAM_CHUNK, TreeEntryKind, VaultKind,
    WatchOpts, WriteError, WriteRefusal, ext_of, file_kind, is_streamed, is_text_file, mime_of,
    open_vault, read_doc, resolve_in_vault, serve, serve_first, sha256_hex, vault_kind_of,
    vault_tree, watch_vault, write_doc,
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

fn watched(
    dir: &Path,
    held: Arc<Mutex<bool>>,
) -> (doki_vault::VaultWatcher, Batches, Arc<Mutex<u32>>) {
    let batches: Batches = Arc::default();
    let errors = Arc::new(Mutex::new(0u32));
    let (b, e) = (batches.clone(), errors.clone());
    let w = watch_vault(
        dir,
        WatchOpts {
            debounce: Duration::from_millis(300),
            on_change: Box::new(move |rels| b.lock().unwrap().push(rels)),
            on_changes: Box::new(|_| {}),
            on_error: Box::new(move || *e.lock().unwrap() += 1),
            is_held: Box::new(move || *held.lock().unwrap()),
        },
    );
    // FSEvents 가 자리를 잡을 때까지
    std::thread::sleep(Duration::from_millis(300));
    (w, batches, errors)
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
    let (_w, batches, _) = watched(dir, Arc::default());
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
    let (w, batches, _) = watched(v.path(), held.clone());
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
    let (_w, _, errors) = watched(&dir, Arc::default());
    fs::remove_dir_all(&dir).unwrap();
    assert!(
        wait_for(|| *errors.lock().unwrap() >= 1, 8),
        "onError after the vault is deleted"
    );
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(*errors.lock().unwrap(), 1);
    // 이미 없는 폴더를 감시해도 던지지 않고 알린다
    let (w2, _, errors2) = watched(&tmp.path().join("never"), Arc::default());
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
    let (w, _, _) = watched(&dir, Arc::default());
    assert!(w.is_alive());
    fs::remove_dir_all(&dir).unwrap();
    assert!(
        wait_for(|| !w.is_alive(), 8),
        "the app re-watches a recreated folder"
    );
}
