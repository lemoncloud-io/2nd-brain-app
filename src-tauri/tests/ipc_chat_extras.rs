//! 채팅 곁일 여섯 명령을 이름·인자로 불러 본다(AC-45) — 선택 영역 고치기(제안 글·취소 뒤 프로세스 없음·입력 거절)·
//! 채팅 답 저장(`outputs/`)·대화 위키로 저장(`Clippings/`)의 거절 종류·채팅 기본값 저장과 복원.
//! 가짜 CLI 가 sh 스크립트라 unix 에서만 돈다. ui-hangul-ignore: 테스트 주석·픽스처 본문
#![cfg(unix)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use doki_cli::resolve::Env;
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

const DOC: &str = "wiki/rust-ownership.md";
const DOC_TEXT: &str = "---\ntype: concept\n---\n\n# 러스트 소유권\n\n값마다 주인이 하나다.\n";
const REPLACED: &str = "값마다 주인이 정확히 하나다.";

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources/git")
        .join(host_target());
    let empty = std::env::temp_dir().join("doki-ipc-chat-extras-empty.gitconfig");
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
        ("wiki/INDEX.md", "# Index\n\n- [[rust-ownership]]\n"),
        ("wiki/TOPIC_MAP.md", "# Topic Map\n\n## Root Topics\n"),
        (DOC, DOC_TEXT),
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

/// 가짜 claude — 프롬프트를 prompts.log 에 쌓고, 지시에 SLOW 가 있으면 자식을 띄워 기다리고(취소 시험),
/// NOMARK 면 표식 없는 답, 아니면 고친 글을 표식에 싸서 답한다
fn fake_claude(dir: &Path) -> PathBuf {
    fs::write(
        dir.join("ok.ndjson"),
        line(&format!(
            "고쳤다.\n<replacement>\n{REPLACED}\n</replacement>"
        )),
    )
    .unwrap();
    fs::write(dir.join("plain.ndjson"), line("표식 없는 답")).unwrap();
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
printf '%s\n---\n' "$prompt" >> "$DIR/prompts.log"
case "$prompt" in
  *SLOW*) sleep 30 & echo $! > "$DIR/child.pid"; wait ;;
  *NOMARK*) cat "$DIR/plain.ndjson" ;;
  *) cat "$DIR/ok.ndjson" ;;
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
    data: PathBuf,
    _data: tempfile::TempDir,
    bin: PathBuf,
}

impl Harness {
    fn new(pick: Option<PathBuf>) -> Self {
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
        let state = AppState::new(
            SettingsStore::new(&data),
            AppInfo::current("0"),
            |_event, _payload| {},
        )
        .with_base_env(env)
        .with_git(Some(git()))
        .with_folder_picker(move || pick.clone());
        let app = mock_builder()
            .manage(state)
            .invoke_handler(specta_builder::<MockRuntime>().invoke_handler())
            .build(mock_context(noop_assets()))
            .expect("mock app");
        let window = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("main window");
        Self {
            _app: app,
            window,
            data,
            _data: data_dir,
            bin,
        }
    }

    fn open(&self) {
        let status = self.call("vault_open", json!({})).unwrap();
        assert_eq!(status["kind"], "full", "{status}");
    }

    fn call(&self, cmd: &str, args: Value) -> Result<Value, Value> {
        invoke(&self.window, cmd, args)
    }

    fn prompts(&self) -> String {
        fs::read_to_string(self.bin.join("prompts.log")).unwrap_or_default()
    }
}

fn invoke(window: &WebviewWindow<MockRuntime>, cmd: &str, args: Value) -> Result<Value, Value> {
    get_ipc_response(
        window,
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

fn edit(selection: &str, instruction: &str) -> Value {
    json!({ "request": {
        "rel": DOC,
        "before": "# 러스트 소유권\n\n",
        "selection": selection,
        "after": "\n",
        "instruction": instruction
    }})
}

fn run_git(git: &Git, dir: &Path, args: &[&str]) -> String {
    git.run(dir, args).unwrap().trim().to_string()
}

fn alive(pid: &str) -> bool {
    let out = std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", pid])
        .output()
        .unwrap();
    let stat = String::from_utf8_lossy(&out.stdout);
    let stat = stat.trim();
    !stat.is_empty() && !stat.starts_with('Z')
}

#[test]
fn inline_edit_returns_the_proposed_text_and_never_writes_the_file() {
    let git = git();
    let (_tmp, dir) = vault(&git);
    let h = Harness::new(Some(dir.clone()));
    h.open();
    let before = run_git(&git, &dir, &["status", "--porcelain"]);

    let text = h
        .call(
            "chat_inline_edit",
            edit("값마다 주인이 하나다.", "더 정확하게"),
        )
        .unwrap();
    assert_eq!(text, json!(REPLACED));

    let prompts = h.prompts();
    assert!(
        prompts.contains("보관함 문서 wiki/rust-ownership.md"),
        "{prompts}"
    );
    assert!(prompts.contains("지시: 더 정확하게"), "{prompts}");
    assert!(
        prompts.contains("<selection>\n값마다 주인이 하나다.\n</selection>"),
        "{prompts}"
    );
    assert_eq!(fs::read_to_string(dir.join(DOC)).unwrap(), DOC_TEXT);
    assert_eq!(run_git(&git, &dir, &["status", "--porcelain"]), before);
}

#[test]
fn inline_edit_says_why_it_cannot_start_or_cannot_read_the_answer() {
    let git = git();
    let (_tmp, dir) = vault(&git);
    let none = Harness::new(None);
    assert_eq!(
        none.call("chat_inline_edit", edit("글", "고쳐"))
            .unwrap_err(),
        json!({ "kind": "no-vault" })
    );

    let h = Harness::new(Some(dir));
    h.open();
    let kind = |selection: &str, instruction: &str| {
        h.call("chat_inline_edit", edit(selection, instruction))
            .unwrap_err()
    };
    assert_eq!(kind("  ", "고쳐"), json!({ "kind": "no-selection" }));
    assert_eq!(kind("글", " "), json!({ "kind": "no-instruction" }));
    assert_eq!(
        kind(&"가".repeat(20_001), "고쳐"),
        json!({ "kind": "too-long" })
    );
    // 입력이 거절이면 AI 는 부르지 않았다
    assert_eq!(h.prompts(), "");
    assert_eq!(kind("글", "NOMARK"), json!({ "kind": "unreadable" }));
    // 보관함 밖·숨은 경로는 요청 자체가 틀렸다
    for rel in ["../outside.md", ".git/config", "/etc/hosts", ""] {
        let mut bad = edit("글", "고쳐");
        bad["request"]["rel"] = json!(rel);
        assert_eq!(
            h.call("chat_inline_edit", bad).unwrap_err(),
            json!({ "kind": "bad-request" }),
            "{rel}"
        );
    }
    assert_eq!(h.prompts().matches("지시:").count(), 1);
}

#[test]
fn canceling_an_inline_edit_leaves_no_cli_process_behind() {
    let git = git();
    let (_tmp, dir) = vault(&git);
    let h = Harness::new(Some(dir));
    h.open();
    let pid_file = h.bin.join("child.pid");

    let started = Instant::now();
    let outcome = std::thread::scope(|s| {
        let window = h.window.clone();
        let run = s.spawn(move || invoke(&window, "chat_inline_edit", edit("글", "SLOW")));
        // 가짜 CLI 가 자식을 띄우면 끊는다
        while !pid_file.is_file() || fs::read_to_string(&pid_file).unwrap().trim().is_empty() {
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "CLI never started"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        h.call("chat_inline_edit_cancel", json!({})).unwrap();
        run.join().unwrap()
    });
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "cancel did not stop it"
    );
    assert_eq!(outcome.unwrap_err(), json!({ "kind": "canceled" }));

    let pid = fs::read_to_string(&pid_file).unwrap().trim().to_string();
    let waited = Instant::now();
    while alive(&pid) {
        assert!(
            waited.elapsed() < Duration::from_secs(5),
            "CLI child {pid} survived"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    // 다음 고치기는 자리가 비어 다시 된다
    let again = h.call("chat_inline_edit", edit("글", "다시")).unwrap();
    assert_eq!(again, json!(REPLACED));
}

#[test]
fn a_chat_answer_is_saved_under_outputs_and_a_chat_under_clippings() {
    let git = git();
    let (_tmp, dir) = vault(&git);
    let h = Harness::new(Some(dir.clone()));
    h.open();

    let path = h
        .call(
            "chat_save_answer",
            json!({ "payload": {
                "vaultDir": dir,
                "question": "소유권이 뭐야?\n자세히",
                "answer": "값마다 주인이 하나다.\n",
                "refs": [DOC, "raw/notes.pdf"]
            }}),
        )
        .unwrap();
    let path = PathBuf::from(path.as_str().unwrap());
    assert!(path.starts_with(dir.join("outputs")), "{path:?}");
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    assert!(name.ends_with("-소유권이-뭐야.md"), "{name}");
    let text = fs::read_to_string(&path).unwrap();
    assert!(
        text.starts_with("---\ntype: query-output\ncreated: \""),
        "{text}"
    );
    assert!(text.contains("question: 소유권이 뭐야? 자세히\n"), "{text}");
    assert!(
        text.contains("sources: [\"[[rust-ownership]]\", raw/notes.pdf]\n"),
        "{text}"
    );
    assert!(
        text.contains("# 소유권이 뭐야?\n\n## Answer\n\n값마다 주인이 하나다.\n\n"),
        "{text}"
    );
    assert!(
        text.contains("## Evidence\n\n- [[rust-ownership]]\n- `raw/notes.pdf`\n"),
        "{text}"
    );

    let saved = h
        .call(
            "chat_save_to_wiki",
            json!({ "payload": {
                "conversationId": "c1",
                "question": "첫 질문",
                "answer": "첫 답"
            }}),
        )
        .unwrap();
    let saved_path = PathBuf::from(saved.as_str().unwrap());
    assert!(
        saved_path.starts_with(dir.join("Clippings")),
        "{saved_path:?}"
    );
    let text = fs::read_to_string(&saved_path).unwrap();
    assert!(text.starts_with("---\ntitle: 첫 질문\nsource: "), "{text}");
    assert!(text.contains("chat:c1"), "{text}");
    assert!(
        text.ends_with("## 질문\n\n첫 질문\n\n## 답\n\n첫 답\n"),
        "{text}"
    );
    // 같은 이름은 덮어쓰지 않는다
    let twice = h
        .call(
            "chat_save_to_wiki",
            json!({ "payload": { "conversationId": "c1", "question": "첫 질문", "answer": "다른 답" }}),
        )
        .unwrap();
    assert_ne!(twice, saved);
    assert_eq!(
        fs::read_to_string(&saved_path).unwrap(),
        text,
        "first file overwritten"
    );
    // 남긴 답은 note 커밋 하나, 입력함 글은 파일만 쓴다(위키화가 커밋한다)
    assert_eq!(
        run_git(&git, &dir, &["log", "--format=%s"]),
        format!(
            "note: {}\nchore: create vault",
            name.trim_end_matches(".md")
        )
    );
    assert_eq!(
        run_git(&git, &dir, &["status", "--porcelain", "--", "outputs"]),
        ""
    );
    assert!(run_git(&git, &dir, &["status", "--porcelain", "--", "Clippings"]).starts_with("?? "));
}

/// doki 템플릿 보관함 — 남긴 답이 `outputs/README.md` Document Map 에 걸려 INDEX 에서 닿는다(템플릿 도달성 검사)
#[test]
fn a_saved_answer_is_linked_from_the_template_outputs_hub() {
    let git = git();
    let (_tmp, dir) = vault(&git);
    fs::write(
        dir.join("outputs/README.md"),
        "# outputs/\n\n## Document Map\n\n- [Lint](2026-08-28-vault-lint.md)\n",
    )
    .unwrap();
    let h = Harness::new(Some(dir.clone()));
    h.open();
    let path = h
        .call(
            "chat_save_answer",
            json!({ "payload": {
                "vaultDir": dir,
                "question": "소유권이 뭐야?",
                "answer": "값마다 주인이 하나다.\n",
                "refs": []
            }}),
        )
        .unwrap();
    let name = PathBuf::from(path.as_str().unwrap())
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        fs::read_to_string(dir.join("outputs/README.md")).unwrap(),
        format!(
            "# outputs/\n\n## Document Map\n\n- [Lint](2026-08-28-vault-lint.md)\n- [소유권이 뭐야?]({name})\n"
        )
    );
    // 답과 허브 줄이 한 커밋 — 다음 위키화 커밋에 쓸려 들어가지 않는다
    assert_eq!(
        run_git(&git, &dir, &["status", "--porcelain", "--", "outputs"]),
        ""
    );
    assert_eq!(
        run_git(&git, &dir, &["show", "--name-only", "--format=%s", "HEAD"]),
        format!(
            "note: {} 외 1\n\noutputs/{name}\noutputs/README.md",
            name.trim_end_matches(".md")
        )
    );
}

#[test]
fn saving_is_refused_for_another_vault_a_running_wikify_or_a_work_branch() {
    let git = git();
    let (_tmp, dir) = vault(&git);
    let h = Harness::new(Some(dir.clone()));
    h.open();
    let save = || {
        h.call(
            "chat_save_answer",
            json!({ "payload": { "question": "질문", "answer": "답", "refs": [] }}),
        )
    };
    let other = tempfile::tempdir().unwrap();
    assert_eq!(
        h.call(
            "chat_save_answer",
            json!({ "payload": { "vaultDir": other.path(), "question": "q", "answer": "a", "refs": [] }})
        )
        .unwrap_err(),
        json!({ "kind": "other-vault" })
    );
    assert_eq!(
        h.call(
            "chat_save_to_wiki",
            json!({ "payload": { "vaultDir": other.path(), "conversationId": "c", "question": "q", "answer": "a" }})
        )
        .unwrap_err(),
        json!({ "kind": "other-vault" })
    );

    fs::create_dir_all(dir.join(".locks")).unwrap();
    fs::write(dir.join(".locks/vault-ingest.lock"), "1").unwrap();
    assert_eq!(save().unwrap_err(), json!({ "kind": "ingest-running" }));
    fs::remove_file(dir.join(".locks/vault-ingest.lock")).unwrap();

    run_git(&git, &dir, &["checkout", "-qb", "app/ingest-2026-12-01"]);
    assert_eq!(
        save().unwrap_err(),
        json!({ "kind": "not-on-default", "workBranch": true })
    );
    run_git(&git, &dir, &["checkout", "-q", "main"]);
    run_git(&git, &dir, &["checkout", "-qb", "feature/x"]);
    assert_eq!(
        save().unwrap_err(),
        json!({ "kind": "not-on-default", "workBranch": false })
    );
    run_git(&git, &dir, &["checkout", "-q", "main"]);
    assert!(save().is_ok());

    // 보관함이 없으면 저장할 곳이 없다
    let none = Harness::new(None);
    assert_eq!(
        none.call(
            "chat_save_answer",
            json!({ "payload": { "question": "q", "answer": "a", "refs": [] }})
        )
        .unwrap_err(),
        json!({ "kind": "no-vault" })
    );
}

#[test]
fn chat_defaults_are_saved_normalized_and_restored() {
    let h = Harness::new(None);
    assert_eq!(
        h.call("settings_get_chat_defaults", json!({})).unwrap(),
        json!({ "permissionMode": "ask", "userSettings": true })
    );
    // 칸마다 자기 값만 보낸다 — 다른 칸을 덮지 않는다
    assert_eq!(
        h.call(
            "settings_set_chat_defaults",
            json!({ "patch": { "permissionMode": "edits" }})
        )
        .unwrap(),
        json!({ "permissionMode": "edits", "userSettings": true })
    );
    assert_eq!(
        h.call(
            "settings_set_chat_defaults",
            json!({ "patch": { "userSettings": false }})
        )
        .unwrap(),
        json!({ "permissionMode": "edits", "userSettings": false })
    );
    // 모르는 모드는 물어보기로 돌아간다
    assert_eq!(
        h.call(
            "settings_set_chat_defaults",
            json!({ "patch": { "permissionMode": "xxx" }})
        )
        .unwrap(),
        json!({ "permissionMode": "ask", "userSettings": false })
    );
    h.call(
        "settings_set_chat_defaults",
        json!({ "patch": { "permissionMode": "all" }}),
    )
    .unwrap();
    // settings.json 에 옛 판과 같은 키로 남는다 — 다른 키는 그대로
    let saved: Value =
        serde_json::from_str(&fs::read_to_string(h.data.join("settings.json")).unwrap()).unwrap();
    assert_eq!(
        saved["chatDefaults"],
        json!({ "permissionMode": "all", "userSettings": false })
    );
    assert!(saved["claudePath"].is_string(), "{saved}");
    assert_eq!(
        h.call("settings_get_chat_defaults", json!({})).unwrap(),
        json!({ "permissionMode": "all", "userSettings": false })
    );
}
