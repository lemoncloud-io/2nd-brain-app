//! 문서 곁기능 명령을 이름·인자로 불러 본다 — 북마크·첨부·템플릿·체크박스 수·`.base` 입력(AC-44).
//! 보관함이 없을 때의 빈 답·거절 종류·바이트(base64) 전달을 본다. ui-hangul-ignore: 테스트 주석

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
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

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources/git")
        .join(host_target());
    let empty = std::env::temp_dir().join("doki-ipc-doc-extras-empty.gitconfig");
    fs::write(&empty, "").unwrap();
    let mut base: BTreeMap<String, String> = std::env::vars().collect();
    base.retain(|k, _| !k.starts_with("GIT_"));
    base.insert(
        "GIT_CONFIG_GLOBAL".into(),
        empty.to_string_lossy().into_owned(),
    );
    base.insert(
        "GIT_CONFIG_SYSTEM".into(),
        empty.to_string_lossy().into_owned(),
    );
    Git::new(
        GitRuntime::from_root(root).expect("run node scripts/fetch-git.mjs"),
        base.into_iter().collect(),
    )
    .unwrap()
}

struct Harness {
    _app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
}

fn harness(data: &Path, pick: PathBuf) -> Harness {
    let state = AppState::new(
        SettingsStore::new(data),
        AppInfo::current("0"),
        |_event, _payload| {},
    )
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
    Harness { _app: app, window }
}

impl Harness {
    fn call(&self, cmd: &str, args: Value) -> Result<Value, Value> {
        get_ipc_response(
            &self.window,
            InvokeRequest {
                cmd: cmd.into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: "tauri://localhost".parse().unwrap(),
                body: InvokeBody::Json(args),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
        .map(|body| body.deserialize::<Value>().unwrap())
    }
}

/// 뼈대 full 보관함(git 없이도 열린다)
fn vault() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    for dir in ["wiki", "raw", "Clippings", "templates"] {
        fs::create_dir_all(d.join(dir)).unwrap();
        fs::write(d.join(dir).join(".gitkeep"), "").unwrap();
    }
    fs::write(d.join("VAULT_RULES.md"), "# rules\n").unwrap();
    fs::write(d.join("wiki/INDEX.md"), "# 목차\n- [x] 하나\n- [ ] 둘\n").unwrap();
    tmp
}

struct Opened {
    h: Harness,
    _v: tempfile::TempDir,
    dir: PathBuf,
    _data: tempfile::TempDir,
}

fn opened() -> Opened {
    let v = vault();
    let data = tempfile::tempdir().unwrap();
    let h = harness(data.path(), v.path().to_path_buf());
    let status = h.call("vault_open", json!({})).unwrap();
    assert_eq!(status["valid"], true, "{status}");
    let dir = PathBuf::from(status["vaultDir"].as_str().unwrap());
    Opened {
        h,
        _v: v,
        dir,
        _data: data,
    }
}

fn kind(err: &Value) -> &str {
    err["kind"].as_str().unwrap()
}

#[test]
fn without_a_vault_lists_are_empty_and_the_rest_says_no_vault() {
    let data = tempfile::tempdir().unwrap();
    let h = harness(data.path(), data.path().to_path_buf());
    assert_eq!(h.call("vault_list_bookmarks", json!({})), Ok(json!([])));
    assert_eq!(h.call("wiki_list_templates", json!({})), Ok(json!([])));
    assert_eq!(
        h.call("wiki_checkbox_counts", json!({ "rels": ["a.md"] })),
        Ok(json!({}))
    );
    for (cmd, args) in [
        ("vault_toggle_bookmark", json!({ "rel": "a.md" })),
        (
            "wiki_save_attachment",
            json!({ "name": "a.png", "data": "AAAA" }),
        ),
        ("vault_read_base", json!({ "rel": "a.base" })),
    ] {
        assert_eq!(kind(&h.call(cmd, args).unwrap_err()), "no-vault", "{cmd}");
    }
}

#[test]
fn bookmarks_toggle_through_the_obsidian_file_and_keep_the_rest() {
    let o = opened();
    fs::create_dir_all(o.dir.join(".obsidian")).unwrap();
    fs::write(
        o.dir.join(".obsidian/bookmarks.json"),
        r#"{"items":[{"type":"search","query":"x"}]}"#,
    )
    .unwrap();
    assert_eq!(
        o.h.call("vault_toggle_bookmark", json!({ "rel": "wiki/INDEX.md" })),
        Ok(json!(["wiki/INDEX.md"]))
    );
    assert_eq!(
        o.h.call("vault_list_bookmarks", json!({})),
        Ok(json!(["wiki/INDEX.md"]))
    );
    let saved: Value =
        serde_json::from_str(&fs::read_to_string(o.dir.join(".obsidian/bookmarks.json")).unwrap())
            .unwrap();
    assert_eq!(saved["items"][0], json!({ "type": "search", "query": "x" }));
    assert_eq!(saved["items"][1]["path"], "wiki/INDEX.md");
    assert!(saved["items"][1]["ctime"].as_i64().unwrap() > 1_700_000_000_000);
    assert_eq!(
        o.h.call("vault_toggle_bookmark", json!({ "rel": "wiki/INDEX.md" })),
        Ok(json!([]))
    );
}

#[test]
fn bookmark_refusals_come_as_kinds() {
    let o = opened();
    assert_eq!(
        o.h.call("vault_toggle_bookmark", json!({ "rel": "" }))
            .unwrap_err(),
        json!({ "kind": "bad-path" })
    );
    assert_eq!(
        o.h.call("vault_toggle_bookmark", json!({ "rel": "../x.md" }))
            .unwrap_err(),
        json!({ "kind": "refused", "why": { "kind": "bookmark-only-vault" } })
    );
    fs::create_dir_all(o.dir.join(".obsidian")).unwrap();
    fs::write(o.dir.join(".obsidian/bookmarks.json"), "{ 깨짐").unwrap();
    assert_eq!(
        o.h.call("vault_toggle_bookmark", json!({ "rel": "wiki/INDEX.md" }))
            .unwrap_err(),
        json!({ "kind": "refused", "why": { "kind": "bookmarks-unreadable" } })
    );
}

#[test]
fn an_attachment_arrives_as_base64_and_lands_under_attachments() {
    let o = opened();
    let bytes: Vec<u8> = (0..=255u8).collect();
    let reply =
        o.h.call(
            "wiki_save_attachment",
            json!({ "name": "도식.png", "data": STANDARD.encode(&bytes) }),
        )
        .unwrap();
    assert_eq!(reply, json!("attachments/도식.png"));
    assert_eq!(fs::read(o.dir.join("attachments/도식.png")).unwrap(), bytes);

    let pasted =
        o.h.call(
            "wiki_save_attachment",
            json!({ "name": "image.png", "data": STANDARD.encode([1u8, 2, 3]) }),
        )
        .unwrap();
    let rel = pasted.as_str().unwrap();
    // Pasted image YYYYMMDDHHMMSS.png — 지역 시각 14자리
    let digits = rel
        .strip_prefix("attachments/Pasted image ")
        .and_then(|r| r.strip_suffix(".png"))
        .unwrap_or_else(|| panic!("{rel}"));
    assert_eq!(digits.len(), 14, "{rel}");
    assert!(digits.bytes().all(|b| b.is_ascii_digit()), "{rel}");
}

#[test]
fn attachment_refusals_come_as_kinds() {
    let o = opened();
    let call = |data: String| {
        o.h.call(
            "wiki_save_attachment",
            json!({ "name": "a.png", "data": data }),
        )
        .unwrap_err()
    };
    assert_eq!(
        call(String::new()),
        json!({ "kind": "refused", "why": { "kind": "attach-empty" } })
    );
    assert_eq!(
        call(STANDARD.encode(vec![0u8; 20 * 1024 * 1024 + 1])),
        json!({ "kind": "refused", "why": { "kind": "attach-too-big" } })
    );
    assert_eq!(
        call("%%%not base64".into()),
        json!({ "kind": "bad-request" })
    );
    // 상한을 넘는 길이는 풀기 전에 거른다 — 풀었다면 깨진 base64 라 bad-request 가 났다
    assert_eq!(
        call("%".repeat(28 * 1024 * 1024)),
        json!({ "kind": "refused", "why": { "kind": "attach-too-big" } })
    );
    assert!(!o.dir.join("attachments").exists());
}

#[test]
fn templates_and_checkbox_counts_answer_like_the_old_handlers() {
    let o = opened();
    fs::write(o.dir.join("templates/회의.md"), "").unwrap();
    fs::write(o.dir.join("templates/daily.md"), "").unwrap();
    assert_eq!(
        o.h.call("wiki_list_templates", json!({})),
        Ok(json!([
            { "rel": "templates/daily.md", "name": "daily" },
            { "rel": "templates/회의.md", "name": "회의" }
        ]))
    );
    assert_eq!(
        o.h.call(
            "wiki_checkbox_counts",
            json!({ "rels": ["wiki/INDEX.md", "../out.md", "VAULT_RULES.md"] })
        ),
        Ok(json!({ "wiki/INDEX.md": { "done": 1, "total": 2 } }))
    );
}

#[test]
fn a_base_comes_with_its_text_and_notes_and_refuses_what_is_not_one() {
    let o = opened();
    fs::write(o.dir.join("p.base"), "views:\n  - type: table\n").unwrap();
    let src =
        o.h.call("vault_read_base", json!({ "rel": "p.base" }))
            .unwrap();
    assert_eq!(src["text"], "views:\n  - type: table\n");
    assert!(src.get("truncated").is_none(), "{src}");
    let rels: Vec<&str> = src["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["rel"].as_str().unwrap())
        .collect();
    assert!(
        rels.contains(&"wiki/INDEX.md") && rels.contains(&"VAULT_RULES.md"),
        "{rels:?}"
    );
    assert_eq!(
        o.h.call("vault_read_base", json!({ "rel": "wiki/INDEX.md" }))
            .unwrap_err(),
        json!({ "kind": "refused", "why": { "kind": "base-invalid" } })
    );
    assert_eq!(
        o.h.call("vault_read_base", json!({ "rel": "없다.base" }))
            .unwrap_err(),
        json!({ "kind": "refused", "why": { "kind": "base-missing" } })
    );
}
