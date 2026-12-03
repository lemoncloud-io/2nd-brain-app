//! 원본 vault-kit `vault_verify.py` 와 같은 보관함에서 같은 판정·같은 결함 문구를 내는지 나란히 돌려 대조한다(AC-14).
//! vault-kit 이 바뀌면 여기가 먼저 깨진다. python3(없으면 python)와 PyYAML 이 필요하다 — 없으면 건너뛰지 않고 실패한다.
//! ui-hangul-ignore: 테스트 주석·볼트 데이터

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use doki_git::{Git, GitRuntime, host_target};
use doki_verify::{VerifyLane, VerifyOutcome, verify_vault};

const RUN_LOG: &str = "---\ntype: run-log\nkind: ingest\nrun_date: \"2026-09-14\"\nauthor: tester\nsummary: \"fake ingest\"\npr:\nprocessed: 1\nnew_notes: 1\nupdated_notes: 0\ntags: []\nsources: []\nnotes: []\n---\n\n# Ingest\n";

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../src-tauri/resources/git")
        .join(host_target());
    let empty = std::env::temp_dir().join("doki-verify-empty.gitconfig");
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

fn kit() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/vault-kit/projects")
}

fn script() -> PathBuf {
    kit().join("second-brain/config/scripts/vault_verify.py")
}

fn write(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn append(dir: &Path, rel: &str, text: &str) {
    let mut old = fs::read_to_string(dir.join(rel)).unwrap();
    old.push_str(text);
    fs::write(dir.join(rel), old).unwrap();
}

fn run(git: &Git, dir: &Path, args: &[&str]) -> String {
    git.run(dir, args).unwrap().trim().to_string()
}

fn commit(git: &Git, dir: &Path, message: &str) {
    run(git, dir, &["add", "-A"]);
    run(
        git,
        dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-q",
            "-m",
            message,
        ],
    );
}

/// 원본 결과 — 통과면 None, 결함이면 `  - ` 줄들
fn python(dir: &Path, base: &str, lane: &str) -> Option<Vec<String>> {
    let bin = ["python3", "python"]
        .into_iter()
        .find(|bin| Command::new(bin).arg("--version").output().is_ok())
        .expect("this parity test needs python3 (or python) on PATH");
    // 원본은 PyYAML 이 없으면 목록·스칼라 frontmatter 를 못 잡는 다른 길로 간다 — Rust 는 PyYAML 길과 같다
    let yaml = Command::new(bin).args(["-c", "import yaml"]).output();
    assert!(
        yaml.is_ok_and(|o| o.status.success()),
        "this parity test needs PyYAML for {bin}: {bin} -m pip install pyyaml"
    );
    let out = Command::new(bin)
        .arg(script())
        .args(["--lane", lane, "--base", base])
        .current_dir(dir)
        .env("VAULT_DIR", dir)
        // Windows 콘솔 코드 페이지로 쓰면 '—' 같은 글자가 깨진다 — 원본 출력을 UTF-8 로 받는다
        .env("PYTHONIOENCODING", "utf-8")
        .output()
        .unwrap();
    match out.status.code() {
        Some(0) => None,
        Some(1) => Some(
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter_map(|l| {
                    l.trim_start()
                        .strip_prefix("- ")
                        .filter(|_| l.starts_with(char::is_whitespace))
                })
                .map(str::to_string)
                .collect(),
        ),
        code => panic!(
            "vault_verify.py exit {code:?}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    }
}

type Setup = fn(&Git, &Path) -> (String, VerifyLane);

fn same(name: &str, setup: Setup) {
    let git = git();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("v");
    fs::create_dir_all(&dir).unwrap();
    doki_vault::create_vault(&git, &dir, &kit().join("doki-app/vault-skeleton"), None)
        .expect("create vault");
    let (base, lane) = setup(&git, &dir);
    let ours = verify_vault(&git, &dir, &base, lane);
    let lane_name = if lane == VerifyLane::Ingest {
        "ingest"
    } else {
        "none"
    };
    let theirs = match python(&dir, &base, lane_name) {
        None => VerifyOutcome::Pass,
        Some(defects) => VerifyOutcome::Fail { defects },
    };
    assert_eq!(ours, theirs, "scenario: {name}");
}

fn head(git: &Git, dir: &Path) -> String {
    run(git, dir, &["rev-parse", "HEAD"])
}

#[test]
fn a_fresh_vault_without_an_ingest_trace() {
    same("fresh ingest", |_, _| ("HEAD".into(), VerifyLane::Ingest));
    same("fresh none", |_, _| ("HEAD".into(), VerifyLane::None));
}

#[test]
fn a_committed_run_log_and_an_untracked_one() {
    same("run-log", |git, dir| {
        let base = head(git, dir);
        write(dir, "outputs/runs/a.md", RUN_LOG);
        commit(git, dir, "run-log");
        write(
            dir,
            "outputs/runs/b.md",
            &RUN_LOG.replace("kind: ingest", "kind: lint"),
        );
        (base, VerifyLane::Ingest)
    });
    same("untracked lint only", |git, dir| {
        let base = head(git, dir);
        write(
            dir,
            "outputs/runs/b.md",
            &RUN_LOG.replace("kind: ingest", "kind: lint"),
        );
        (base, VerifyLane::Ingest)
    });
}

#[test]
fn frontmatter_shapes_no_parser_accepts() {
    same("structure", |git, dir| {
        write(dir, "wiki/tab.md", "---\ntags:\n\t- a\n---\n");
        write(dir, "wiki/dup.md", "---\ntitle: a\ntitle: b\n---\n");
        write(dir, "wiki/seq.md", "---\nup: \"[[x]]\"\n  - orphan\n---\n");
        write(dir, "wiki/open.md", "---\ntitle: a\n");
        write(
            dir,
            "wiki/ok.md",
            "---\ntitle: \"quoted \\\" still\"\nbody: |\n  - not a seq\nitems:\n  - name: a\n  - name: b\n---\n",
        );
        write(dir, "wiki/list.md", "---\n- a\n- b\n---\n");
        write(dir, "wiki/scalar.md", "---\njust text\n---\n");
        write(dir, "wiki/empty.md", "---\n---\n");
        write(
            dir,
            "wiki/nested.md",
            "---\na:\n  b: 1\n  b: 2\nc:\n  b: 3\n---\n",
        );
        write(
            dir,
            "wiki/multi.md",
            "---\nq: 'open\n  still: open\n  closed'\nq2: x\n---\n",
        );
        write(dir, "wiki/dots.md", "---\ntitle: a\n...\nbody\n");
        write(
            dir,
            "wiki/crlf.md",
            "---\r\ntitle: a\r\ntitle: b\r\n---\r\n",
        );
        write(dir, "raw/skip.md", "---\ntitle: a\ntitle: b\n---\n");
        commit(git, dir, "pages");
        ("HEAD".into(), VerifyLane::None)
    });
}

#[test]
fn raw_is_append_only() {
    same("raw", |git, dir| {
        write(dir, "raw/keep.md", "a\n");
        write(dir, "raw/gone.md", "b\n");
        write(dir, "raw/move.md", "c\n");
        commit(git, dir, "raw");
        let base = head(git, dir);
        write(dir, "raw/keep.md", "changed\n");
        fs::remove_file(dir.join("raw/gone.md")).unwrap();
        run(git, dir, &["mv", "raw/move.md", "raw/moved.md"]);
        write(dir, "raw/new.md", "d\n");
        commit(git, dir, "touch raw");
        (base, VerifyLane::None)
    });
}

/// 메모리 파일을 정확히 `size` 바이트로 채운다
fn pad_memory(dir: &Path, size: usize) {
    let path = dir.join("wiki/VAULT_MEMORY.md");
    let mut text = fs::read_to_string(&path).unwrap();
    text.push_str(&"z".repeat(size - text.len() - 1));
    text.push('\n');
    assert_eq!(text.len(), size);
    fs::write(path, text).unwrap();
}

#[test]
fn memory_size_and_markers() {
    same("memory", |_, dir| {
        let marker = format!("- Last Ingest: {}\n", "x".repeat(220));
        append(
            dir,
            "wiki/VAULT_MEMORY.md",
            &format!(
                "{marker}- Last Lint: a\n- Last Lint: b\n- Last Ask: c\n- Last Ask: d\n{}\n",
                "y".repeat(8200)
            ),
        );
        ("HEAD".into(), VerifyLane::None)
    });
    // 원본은 `>= 8192` — 정확히 8192 바이트는 결함, 8191 은 통과
    same("memory 8192", |_, dir| {
        pad_memory(dir, 8192);
        ("HEAD".into(), VerifyLane::None)
    });
    same("memory 8191", |_, dir| {
        pad_memory(dir, 8191);
        ("HEAD".into(), VerifyLane::None)
    });
    same("memory missing", |_, dir| {
        fs::remove_file(dir.join("wiki/VAULT_MEMORY.md")).unwrap();
        ("HEAD".into(), VerifyLane::None)
    });
}

#[test]
fn volume_line_drift_and_topics() {
    same("volume", |git, dir| {
        write(dir, "outputs/runs/r.md", RUN_LOG);
        write(
            dir,
            "outputs/runs/s.md",
            &RUN_LOG
                .replace("2026-09-14", "2026-10-02")
                .replace("processed: 1", "processed: 4"),
        );
        write(dir, "wiki/topics/root.md", "---\nup:\ntitle: root\n---\n");
        write(dir, "wiki/topics/sub.md", "---\nup: \"[[root]]\"\n---\n");
        write(dir, "wiki/topics/plain.md", "# no frontmatter\n");
        // 따옴표만 있는 값과 블록 끝의 빈 값은 루트다
        write(dir, "wiki/topics/quoted.md", "---\nup: \"\"\n---\n");
        write(dir, "wiki/topics/last.md", "---\ntitle: last\nup:\n---\n");
        write(dir, "wiki/note.md", "# note\n");
        // pathlib glob 은 점으로 시작하는 이름도 잡는다(외장 드라이브의 `._x.md`)
        write(dir, "wiki/._note.md", "x\n");
        write(
            dir,
            "wiki/topics/.hidden.md",
            "---\nup: \"[[root]]\"\n---\n",
        );
        write(dir, "outputs/runs/.r.md", RUN_LOG);
        write(
            dir,
            "docs/vault-ingest-log.md",
            "- Last Ingest: 2026-08-01 processed 3 clippings\n- Last Ingest: 2026-07-01\n",
        );
        append(
            dir,
            "wiki/VAULT_MEMORY.md",
            "- Volume to date: 5 ingest runs / 1 clippings (2026-01-01 → 2026-01-02) → wiki 0 notes(실측 x), 토픽 0 root + 0 sub\n",
        );
        commit(git, dir, "volume");
        ("HEAD".into(), VerifyLane::None)
    });
    same("volume unparsed", |_, dir| {
        append(dir, "wiki/VAULT_MEMORY.md", "- Volume to date: many\n");
        ("HEAD".into(), VerifyLane::None)
    });
}

#[test]
fn next_action_shapes() {
    same("next_action", |git, dir| {
        write(
            dir,
            "wiki/semi.md",
            "---\ntitle: a\nnext_action: \"a; b\"\n---\n",
        );
        write(
            dir,
            "wiki/long.md",
            &format!("---\nnext_action: '{}'\n---\n", "가".repeat(101)),
        );
        write(
            dir,
            "wiki/fits.md",
            &format!("---\nnext_action: '{}'\n---\n", "가".repeat(100)),
        );
        write(
            dir,
            "wiki/seq.md",
            "---\nnext_action:\n  - \"ok\"\n\n  - x; y\nup:\n---\n",
        );
        write(dir, "wiki/flow.md", "---\nnext_action: [a, b]\n---\n");
        write(dir, "wiki/block.md", "---\nnext_action: >-\n  a\n---\n");
        write(dir, "wiki/empty.md", "---\nnext_action: []\n---\n");
        write(
            dir,
            "wiki/broken.md",
            "---\nnext_action: \"a; b\"\nnext_action: c\n---\n",
        );
        write(
            dir,
            "wiki/crlf.md",
            "---\r\ntitle: a\r\nnext_action: \"a; b\"\r\n---\r\n",
        );
        write(
            dir,
            "wiki/sep.md",
            "---\nnext_action: \"a\u{2028}b; c\"\n---\n",
        );
        write(dir, "raw/skip.md", "---\nnext_action: \"a; b\"\n---\n");
        commit(git, dir, "next_action");
        ("HEAD".into(), VerifyLane::None)
    });
}

#[test]
fn a_folder_that_is_not_a_vault_is_unavailable() {
    let git = git();
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(
        verify_vault(&git, tmp.path(), "HEAD", VerifyLane::None),
        VerifyOutcome::Unavailable {
            expected: vec![
                "wiki".into(),
                "raw".into(),
                "Clippings".into(),
                "templates".into()
            ]
        }
    );
}
