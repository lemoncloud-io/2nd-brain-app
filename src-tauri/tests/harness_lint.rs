//! 하네스 S05 — 구조 점검(`wiki_lint`)을 창 없이 돈다. 엔진은 쓰지 않는다(순수 코드 점검: 끊긴 링크 · 들어오는/나가는
//! 링크 없음 + 속성 블록 · append-only 검증). 일부러 위반을 심은 보관함과 깨끗한 문서를 함께 두고, 심은 것이 모두 잡히는지 ·
//! 깨끗한 문서에 거짓 경보가 없는지 · 점검이 보관함(git 상태)을 바꾸지 않는지를 확인하고 지표 한 줄을 JSON Lines 로
//! 덧붙인다(`DOKI_HARNESS_RUNS`, 없으면 임시 폴더의 `runs.jsonl`). AI 점검(`lint_ai_run`)은 엔진이 있어야 해서 여기서 다루지 않는다.
//! ui-hangul-ignore: 테스트 주석 · 볼트 데이터

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

use doki_git::{Git, GitRuntime, host_target};
use doki_lib::{AppInfo, AppState, specta_builder};
use doki_settings::SettingsStore;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, WebviewWindow, WebviewWindowBuilder};

/// 번들 git — 없으면(`fetch-git.mjs` 를 못 돌린 PC) 시스템 git 을 번들 모양 폴더로 이어 쓴다. `harness_s01.rs` 와 같다
fn git_runtime(scratch: &Path) -> GitRuntime {
    let bundled = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources/git")
        .join(host_target());
    if let Ok(runtime) = GitRuntime::from_root(&bundled) {
        return runtime;
    }
    let out = |args: &[&str]| {
        let o = std::process::Command::new("git")
            .args(args)
            .output()
            .unwrap();
        String::from_utf8(o.stdout).unwrap().trim().to_string()
    };
    let root = scratch.join("git-root");
    if let Ok(runtime) = GitRuntime::from_root(&root) {
        return runtime;
    }
    fs::create_dir_all(root.join("bin")).unwrap();
    fs::create_dir_all(root.join("libexec")).unwrap();
    let which = out(&["--exec-path"]);
    let bin = PathBuf::from(which.clone())
        .ancestors()
        .find_map(|a| {
            let c = a.join("bin/git");
            c.is_file().then_some(c)
        })
        .unwrap_or_else(|| PathBuf::from("/usr/bin/git"));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(bin, root.join("bin/git")).unwrap();
        std::os::unix::fs::symlink(which, root.join("libexec/git-core")).unwrap();
    }
    // Windows 는 CI 가 `node scripts/fetch-git.mjs` 로 번들 git 을 둔다
    #[cfg(not(unix))]
    let _ = (bin, which);
    GitRuntime::from_root(root)
        .expect("bundled git (run `node scripts/fetch-git.mjs`) or system git")
}

fn new_git(scratch: &Path) -> Git {
    let empty = scratch.join("empty.gitconfig");
    fs::write(&empty, "").unwrap();
    let mut base: BTreeMap<String, String> = std::env::vars().collect();
    base.retain(|k, _| !k.starts_with("GIT_"));
    // Windows: canonicalize 가 만든 `\\?\` 경로를 git 이 설정 파일로 못 읽는다 — 접두를 뗀다
    let empty = empty.to_string_lossy();
    let empty = empty.strip_prefix(r"\\?\").unwrap_or(&empty).to_string();
    for key in ["GIT_CONFIG_GLOBAL", "GIT_CONFIG_SYSTEM"] {
        base.insert(key.into(), empty.clone());
    }
    Git::new(git_runtime(scratch), base.into_iter().collect()).unwrap()
}

struct Harness {
    _app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
}

impl Harness {
    fn new(git: Git, data: &Path, vault: &Path) -> Self {
        let state = AppState::new(SettingsStore::new(data), AppInfo::current("0"), |_, _| {})
            .with_git(Some(git));
        state.attach_vault(vault);
        let app = mock_builder()
            .manage(state)
            .invoke_handler(specta_builder::<MockRuntime>().invoke_handler())
            .build(mock_context(noop_assets()))
            .expect("mock app");
        let window = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("main window");
        Self { _app: app, window }
    }

    fn call(&self, cmd: &str, args: Value) -> Result<Value, Value> {
        get_ipc_response(
            &self.window,
            InvokeRequest {
                cmd: cmd.into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: doki_lib::nav::APP_ORIGIN.parse().unwrap(),
                body: InvokeBody::Json(args),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
        .map(|body| body.deserialize::<Value>().unwrap())
    }
}

fn write(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn run_git(git: &Git, dir: &Path, args: &[&str]) -> String {
    git.run(dir, args).unwrap().trim().to_string()
}

fn append_metric(path: &Path, line: &Value) {
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap();
    writeln!(f, "{line}").unwrap();
}

/// 깨끗한 문서 둘 — 서로 링크하고 속성 블록이 정상이다. 점검이 이 둘을 건드리면 거짓 경보다
const CLEAN: [&str; 2] = ["wiki/clean-a.md", "wiki/clean-b.md"];

/// 심은 위반. 지킬 문서 · 이름 · 잡혀야 하는 곳
fn plant(dir: &Path) {
    // 깨끗한 문서: 서로 링크 + 심은 문서로 가는 링크(심은 문서가 고아가 되지 않게)
    write(
        dir,
        "wiki/clean-a.md",
        "---\ntitle: clean a\nnext_action:\n  - read clean b\n---\n# clean a\n\n[[clean-b]] [[broken]] [[lonely]] [[dupkey]] [[unterminated]] [[tabs]] [[next]]\n",
    );
    write(
        dir,
        "wiki/clean-b.md",
        "---\ntitle: clean b\n---\n# clean b\n\n[[clean-a]]\n",
    );
    // 끊긴 링크(6번째 줄)
    write(
        dir,
        "wiki/broken.md",
        "---\ntitle: broken\n---\n# broken\n\n[[no-such-page]] [[clean-a]]\n",
    );
    // 나가는 링크 없음(들어오는 링크는 clean-a)
    write(dir, "wiki/lonely.md", "---\ntitle: lonely\n---\n# lonely\n");
    // 들어오는 링크 없음
    write(
        dir,
        "wiki/orphan.md",
        "---\ntitle: orphan\n---\n# orphan\n\n[[clean-a]]\n",
    );
    // 속성 블록 결함 넷
    write(
        dir,
        "wiki/dupkey.md",
        "---\ntitle: a\ntitle: b\n---\n# d\n\n[[clean-a]]\n",
    );
    write(
        dir,
        "wiki/unterminated.md",
        "---\ntitle: u\n# u\n\n[[clean-a]]\n",
    );
    write(
        dir,
        "wiki/tabs.md",
        "---\ntitle: t\ntags:\n\t- x\n---\n# t\n\n[[clean-a]]\n",
    );
    write(
        dir,
        "wiki/next.md",
        "---\ntitle: n\nnext_action: \"do a; do b\"\n---\n# n\n\n[[clean-a]]\n",
    );
    // append-only: 커밋한 뒤 작업 폴더에서 고친다(아래 `commit` 다음에)
    write(dir, "raw/old.md", "# old\n");
}

type Checks = Vec<(&'static str, bool)>;

/// 점검 결과에 `kind`·`rel` 이 있는가
fn has_finding(structure: &[Value], kind: &str, rel: &str) -> bool {
    structure
        .iter()
        .any(|f| f["kind"] == kind && f["rel"] == rel)
}

#[test]
fn s05_structure_lint_catches_planted_and_spares_clean() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let metrics = std::env::var_os("DOKI_HARNESS_RUNS")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("runs.jsonl"));
    let (data, dir) = (root.join("data"), root.join("vault"));
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(&dir).unwrap();

    let git = new_git(&root);
    let skeleton = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../resources/vault-kit/projects/doki-app/vault-skeleton");
    doki_vault::create_vault(&git, &dir, &skeleton, None).expect("create vault");
    plant(&dir);
    run_git(&git, &dir, &["add", "-A"]);
    run_git(
        &git,
        &dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-q",
            "-m",
            "plant",
        ],
    );
    // 커밋 뒤에 raw 를 고쳐 append-only 위반을 만든다
    write(&dir, "raw/old.md", "# old\n\nedited\n");

    let h = Harness::new(new_git(&root), &data, &dir);
    let status_before = run_git(&git, &dir, &["status", "--porcelain"]);
    let head_before = run_git(&git, &dir, &["rev-parse", "HEAD"]);
    let started_at = jiff::Timestamp::now().to_string();
    let t0 = Instant::now();
    let report = h.call("wiki_lint", json!({})).expect("wiki_lint");
    let duration_ms = t0.elapsed().as_millis() as u64;
    let status_after = run_git(&git, &dir, &["status", "--porcelain"]);
    let head_after = run_git(&git, &dir, &["rev-parse", "HEAD"]);

    let structure = report["structure"].as_array().expect("structure");
    let defects: Vec<&str> = report["verify"]["defects"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let defect_with = |needle: &str| defects.iter().any(|d| d.contains(needle));
    // 깨끗한 문서를 가리키는 결과 — 구조 결과의 rel · 결함 문구의 앞머리
    let clean_flagged = CLEAN.iter().any(|rel| {
        structure.iter().any(|f| f["rel"] == *rel) || defects.iter().any(|d| d.starts_with(rel))
    });

    let checks: Checks = vec![
        (
            "broken link caught with line",
            structure.contains(
                &json!({ "kind": "broken-link", "rel": "wiki/broken.md", "line": 6, "target": "no-such-page" }),
            ),
        ),
        (
            "orphan caught",
            has_finding(structure, "orphan", "wiki/orphan.md"),
        ),
        (
            "no-outlinks caught",
            has_finding(structure, "no-outlinks", "wiki/lonely.md"),
        ),
        (
            "duplicate frontmatter key caught",
            defect_with("wiki/dupkey.md:3 duplicate key `title`"),
        ),
        (
            "unterminated frontmatter caught",
            defect_with("wiki/unterminated.md: unterminated frontmatter"),
        ),
        (
            "tab indentation caught",
            defect_with("wiki/tabs.md:4 tab used for indentation"),
        ),
        (
            "next_action with ';' caught",
            defect_with("wiki/next.md:3 next_action scalar uses ';'"),
        ),
        (
            "append-only edit of raw caught",
            defect_with("append-only violation (M): raw/old.md"),
        ),
        ("no false alarm on clean pages", !clean_flagged),
        // 심은 것(구조 3 + 속성 4 + append-only 1) 말고는 아무것도 안 나온다 — 뼈대 문서에도 거짓 경보가 없다
        (
            "no findings beyond the planted ones",
            structure.len() == 3 && defects.len() == 5,
        ),
        (
            "lint leaves the vault untouched",
            status_before == status_after && head_before == head_after,
        ),
    ];
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    append_metric(
        &metrics,
        &json!({
            "scenario": "S05",
            "engine": "none",
            "started_at": started_at,
            "duration_ms": duration_ms,
            "tool_calls": 0,
            "context_tokens": null,
            "cost_usd": 0,
            "checks_passed": passed,
            "checks_total": checks.len(),
            "findings_structure": structure.len(),
            "findings_verify": defects.len(),
        }),
    );
    println!(
        "S05 duration_ms={duration_ms} checks={passed}/{} structure={} verify={}",
        checks.len(),
        structure.len(),
        defects.len()
    );
    let failed: Vec<&str> = checks
        .iter()
        .filter(|(_, ok)| !*ok)
        .map(|(n, _)| *n)
        .collect();
    assert!(
        failed.is_empty(),
        "failed checks: {failed:?}\nstructure: {structure:?}\ndefects: {defects:?}"
    );
}
