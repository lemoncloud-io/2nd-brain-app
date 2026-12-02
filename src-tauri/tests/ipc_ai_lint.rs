//! AI 점검·합치기 명령을 이름·인자로 불러 본다(AC-25) — 가짜 claude 가 점검 블록·합친 본문을 답하면
//! 점검 결과가 승인 탭 검토 항목에 쌓이고, 합치기 제안을 받으면 `edit:` 커밋 하나, 되돌리면 `undo:` 커밋 하나다.
//! 점검은 버튼(lint_ai_run)을 눌렀을 때만 AI 를 부른다. 가짜 CLI 가 sh 스크립트라 unix 에서만 돈다.
//! ui-hangul-ignore: 테스트 주석·픽스처 본문
#![cfg(unix)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use doki_cli::resolve::Env;
use doki_git::{Git, GitRuntime, host_target};
use doki_lib::{AppInfo, AppState, events, specta_builder};
use doki_settings::SettingsStore;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, WebviewWindow, WebviewWindowBuilder};

type Seen = Arc<Mutex<Vec<(String, Value)>>>;

const KEEP: &str = "wiki/rust-ownership.md";
const DROP: &str = "wiki/borrowing.md";
const KEEP_TEXT: &str = "---\ntype: concept\n---\n\n# 러스트 소유권\n\n값마다 주인이 하나다.\n";
const DROP_TEXT: &str = "---\ntype: concept\n---\n\n# 빌림 규칙\n\n참조는 빌린다.\n";
const INDEX_TEXT: &str = "# Index\n\n- [[rust-ownership]]\n- [[rust-ownership]]\n- [[borrowing]]\n";
const MERGED: &str = "# 러스트 소유권\n\n값마다 주인이 하나다. 참조는 빌린다.\n";

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources/git")
        .join(host_target());
    let empty = std::env::temp_dir().join("doki-ipc-lint-empty.gitconfig");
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

fn vault(git: &Git) -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let d = fs::canonicalize(tmp.path()).unwrap();
    for (rel, text) in [
        ("VAULT_RULES.md", "# rules\n"),
        ("Clippings/.gitkeep", ""),
        ("raw/.gitkeep", ""),
        ("templates/.gitkeep", ""),
        ("outputs/runs/.gitkeep", ""),
        ("wiki/topics/.gitkeep", ""),
        ("wiki/INDEX.md", INDEX_TEXT),
        ("wiki/TOPIC_MAP.md", "# Topic Map\n\n## Root Topics\n"),
        (KEEP, KEEP_TEXT),
        (DROP, DROP_TEXT),
    ] {
        let full = d.join(rel);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, text).unwrap();
    }
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec!["config", "user.name", "Test User"],
        vec!["config", "user.email", "t@example.com"],
        vec!["add", "-A"],
        vec!["commit", "-qm", "chore: create vault"],
    ] {
        git.run(&d, &args).unwrap();
    }
    (tmp, d)
}

fn line(text: &str) -> String {
    let assistant =
        json!({"type": "assistant", "message": {"content": [{"type": "text", "text": text}]}});
    format!(
        "{assistant}\n{}\n",
        json!({"type": "result", "subtype": "success", "is_error": false})
    )
}

/// 가짜 claude — 로그인 상태·버전은 바로 답하고, 프롬프트를 받으면 첫 줄을 calls.log 에 적고
/// 합치기 프롬프트면 합친 본문, 아니면 점검 블록을 답한다
fn fake_claude(dir: &Path) -> PathBuf {
    let lint = format!(
        "---LINT: duplicate|medium|소유권 중복|{DROP} + {KEEP}---\n둘 다 소유권을 다룬다\n---END LINT---\n---LINT: missing-page|low|수명|wiki/lifetimes.md---\n수명 페이지가 없다\n---END LINT---"
    );
    fs::write(dir.join("lint.ndjson"), line(&lint)).unwrap();
    fs::write(
        dir.join("merge.ndjson"),
        line(&format!("합쳤다.\n<merged>\n{MERGED}</merged>")),
    )
    .unwrap();
    fs::write(
        dir.join("status.json"),
        json!({"loggedIn": true, "authMethod": "claude.ai", "email": "user@example.com"})
            .to_string(),
    )
    .unwrap();
    let script = dir.join("claude");
    fs::write(
        &script,
        r#"#!/bin/sh
DIR="$(cd "$(dirname "$0")" && pwd)"
if [ "$1" = "auth" ] && [ "$2" = "status" ]; then cat "$DIR/status.json"; exit 0; fi
if [ "$1" = "--version" ]; then echo "2.1.0 (Claude Code)"; exit 0; fi
prompt="$(cat)"
printf '%s
' "$prompt" | head -n 1 >> "$DIR/calls.log"
case "$prompt" in
  *"한 페이지로 합쳐라"*) cat "$DIR/merge.ndjson" ;;
  *) cat "$DIR/lint.ndjson" ;;
esac
exit 0
"#,
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    script
}

struct Harness {
    _app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    events: Seen,
    _data: tempfile::TempDir,
    bin: PathBuf,
}

impl Harness {
    fn new(pick: PathBuf) -> Self {
        let data_dir = tempfile::tempdir().unwrap();
        let data = data_dir.path().to_path_buf();
        let bin = data.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let claude = fake_claude(&bin);
        fs::write(
            data.join("settings.json"),
            json!({ "claudePath": claude }).to_string(),
        )
        .unwrap();
        let env: Env = [
            ("HOME".to_string(), data.to_string_lossy().into_owned()),
            ("PATH".to_string(), "/usr/bin:/bin".to_string()),
        ]
        .into_iter()
        .collect();
        let events: Seen = Arc::default();
        let sink = Arc::clone(&events);
        let state = AppState::new(
            SettingsStore::new(&data),
            AppInfo::current("0"),
            move |e, p| sink.lock().unwrap().push((e.to_string(), p)),
        )
        .with_base_env(env)
        .with_git(Some(git()))
        .with_folder_picker(move || Some(pick.clone()));
        let app = mock_builder()
            .manage(state)
            .invoke_handler(specta_builder::<MockRuntime>().invoke_handler())
            .build(mock_context(noop_assets()))
            .expect("mock app");
        let window = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("main window");
        let h = Self {
            _app: app,
            window,
            events,
            _data: data_dir,
            bin,
        };
        let status = h.call("vault_open", json!({}));
        assert_eq!(status["kind"], "full", "{status}");
        h
    }

    fn call(&self, cmd: &str, args: Value) -> Value {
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
        .unwrap_or_else(|err| panic!("{cmd} failed: {err:?}"))
    }

    /// AI 에 보낸 프롬프트의 첫 줄들
    fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.bin.join("calls.log"))
            .map(|t| t.lines().map(str::to_string).collect())
            .unwrap_or_default()
    }

    fn seen(&self, event: &str) -> Vec<Value> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| e == event)
            .map(|(_, p)| p.clone())
            .collect()
    }
}

fn run_git(git: &Git, dir: &Path, args: &[&str]) -> String {
    git.run(dir, args).unwrap().trim().to_string()
}

#[test]
fn the_ai_check_runs_only_when_asked_and_feeds_the_review_tab() {
    let git = git();
    let (_tmp, dir) = vault(&git);
    let h = Harness::new(dir.clone());
    // 열 때 앱이 남기는 파일(purpose.md)은 기준에 넣는다
    let opened = run_git(&git, &dir, &["status", "--porcelain"]);

    // 목록·검토 항목·점검 페이지 수를 봐도 AI 는 부르지 않는다
    let pages = h.call("wiki_list_pages", json!({}));
    assert_eq!(
        h.call("lint_ai_pages", json!({})),
        json!(pages.as_array().unwrap().len())
    );
    assert_eq!(h.call("review_items_list", json!({})), json!([]));
    h.call("wiki_lint", json!({}));
    assert!(h.calls().is_empty(), "{:?}", h.calls());
    assert!(h.seen(events::LINT_AI_EVENT).is_empty());

    let result = h.call("lint_ai_run", json!({}));
    assert_eq!(result["status"], "found", "{result}");
    let findings = result["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 2, "{result}");
    assert_eq!(findings[0]["kind"], "duplicate");
    assert_eq!(findings[0]["rel"], DROP);
    assert_eq!(findings[0]["rel2"], KEEP);
    assert_eq!(findings[1]["kind"], "missing-page");
    assert!(findings[1].get("rel2").is_none(), "{result}");
    assert_eq!(h.calls().len(), 1, "one AI call");
    assert!(
        h.calls()[0].contains("위키 페이지 요약을 점검해"),
        "{:?}",
        h.calls()
    );
    // 진행은 lint:ai-event 로 흐르고 끝에 done 하나
    let streamed = h.seen(events::LINT_AI_EVENT);
    assert!(streamed.iter().any(|e| e["type"] == "text"), "{streamed:?}");
    assert_eq!(streamed.last().unwrap()["type"], "done", "{streamed:?}");

    let items = h.call("review_items_list", json!({}));
    let kinds: Vec<&str> = items
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, vec!["duplicate", "missing-page"], "{items}");
    assert_eq!(items[0]["source"], "ai-lint");
    assert_eq!(items[0]["rel"], DROP);
    // 점검은 보관함을 쓰지 않는다
    assert_eq!(run_git(&git, &dir, &["status", "--porcelain"]), opened);
    assert_eq!(run_git(&git, &dir, &["rev-list", "--count", "HEAD"]), "1");
}

#[test]
fn a_merge_is_proposed_accepted_and_undone_through_the_app() {
    let git = git();
    let (_tmp, dir) = vault(&git);
    let h = Harness::new(dir.clone());
    let opened = run_git(&git, &dir, &["status", "--porcelain"]);

    let proposed = h.call("merge_propose", json!({"relA": DROP, "relB": KEEP}));
    assert_eq!(proposed["status"], "proposed", "{proposed}");
    let proposal = &proposed["proposal"];
    assert_eq!(proposal["keep"]["rel"], KEEP, "{proposal}");
    assert_eq!(proposal["drop"]["rel"], DROP);
    assert_eq!(proposal["body"], MERGED);
    assert_eq!(
        proposal["edits"],
        json!([{"rel": "wiki/INDEX.md", "count": 1}])
    );
    assert!(
        h.calls()[0].contains("한 페이지로 합쳐라"),
        "{:?}",
        h.calls()
    );
    // 제안은 파일을 쓰지 않는다
    assert_eq!(run_git(&git, &dir, &["status", "--porcelain"]), opened);

    let applied = h.call(
        "merge_apply",
        json!({"input": {
            "keep": KEEP,
            "drop": DROP,
            "body": proposal["body"],
            "keepHash": proposal["keep"]["hash"],
            "dropHash": proposal["drop"]["hash"],
        }}),
    );
    assert_eq!(applied["status"], "merged", "{applied}");
    assert_eq!(applied["edited"], 1);
    let commit = applied["commit"].as_str().unwrap().to_string();
    assert_eq!(
        run_git(&git, &dir, &["log", "-1", "--format=%s"]),
        "edit: merge borrowing into rust-ownership"
    );
    assert_eq!(run_git(&git, &dir, &["rev-list", "--count", "HEAD"]), "2");
    assert!(!dir.join(DROP).exists());
    let keep = fs::read_to_string(dir.join(KEEP)).unwrap();
    assert!(keep.contains("aliases:\n  - 빌림 규칙\n"), "{keep}");
    assert!(keep.ends_with(MERGED), "{keep}");
    assert_eq!(
        fs::read_to_string(dir.join("wiki/INDEX.md")).unwrap(),
        "# Index\n\n- [[rust-ownership]]\n- [[rust-ownership]]\n- [[rust-ownership]]\n"
    );

    let undone = h.call("merge_undo", json!({"commit": commit}));
    assert_eq!(undone["status"], "undone", "{undone}");
    assert_eq!(
        run_git(&git, &dir, &["log", "-1", "--format=%s"]),
        "undo: merge borrowing"
    );
    assert_eq!(fs::read_to_string(dir.join(KEEP)).unwrap(), KEEP_TEXT);
    assert_eq!(fs::read_to_string(dir.join(DROP)).unwrap(), DROP_TEXT);
    assert_eq!(
        fs::read_to_string(dir.join("wiki/INDEX.md")).unwrap(),
        INDEX_TEXT
    );
    // 한 번 되돌린 합치기는 다시 되돌리지 않는다
    let again = h.call("merge_undo", json!({"commit": commit}));
    assert_eq!(again["reason"]["kind"], "undo-changed", "{again}");
}

#[test]
fn a_stale_proposal_and_a_page_outside_the_wiki_are_refused() {
    let git = git();
    let (_tmp, dir) = vault(&git);
    let h = Harness::new(dir.clone());
    let proposed = h.call("merge_propose", json!({"relA": KEEP, "relB": DROP}));
    let proposal = &proposed["proposal"];
    fs::write(dir.join(DROP), "# 빌림 규칙\n\n바뀌었다.\n").unwrap();
    let stale = h.call(
        "merge_apply",
        json!({"input": {
            "keep": KEEP,
            "drop": DROP,
            "body": MERGED,
            "keepHash": proposal["keep"]["hash"],
            "dropHash": proposal["drop"]["hash"],
        }}),
    );
    assert_eq!(stale["reason"]["kind"], "stale", "{stale}");
    let outside = h.call(
        "merge_propose",
        json!({"relA": KEEP, "relB": "VAULT_RULES.md"}),
    );
    assert_eq!(outside["reason"]["kind"], "only-wiki", "{outside}");
    assert_eq!(run_git(&git, &dir, &["rev-list", "--count", "HEAD"]), "1");
}
