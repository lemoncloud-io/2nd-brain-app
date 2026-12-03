//! 파일 트리 편집 명령을 이름·인자로 불러 본다 — 새 노트·새 폴더·이름 바꾸기·옮기기·휴지통·바쁨 거절·변경 알림(AC-43).
//! 휴지통은 OS 휴지통 대신 임시 폴더로 보낸다(주입). ui-hangul-ignore: 테스트 주석

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use doki_git::{Git, GitRuntime, host_target};
use doki_lib::{AppInfo, AppState, events, specta_builder};
use doki_settings::SettingsStore;
use doki_vault::EditLock;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Manager, WebviewWindow, WebviewWindowBuilder};

type Seen = Arc<Mutex<Vec<(String, Value)>>>;

fn git() -> Git {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources/git")
        .join(host_target());
    let empty = std::env::temp_dir().join("doki-ipc-tree-empty.gitconfig");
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
    app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    events: Seen,
}

fn harness(data: &Path, pick: PathBuf, trash_dir: PathBuf) -> Harness {
    let events: Seen = Arc::default();
    let seen = events.clone();
    let state = AppState::new(
        SettingsStore::new(data),
        AppInfo::current("0"),
        move |event, payload| seen.lock().unwrap().push((event.to_string(), payload)),
    )
    .with_git(Some(git()))
    .with_folder_picker(move || Some(pick.clone()))
    // OS 휴지통 대신 임시 폴더로 — 지워진 항목은 거기서 찾는다
    .with_trash(move |path| {
        let name = path.file_name().ok_or("no name")?;
        fs::rename(path, trash_dir.join(name)).map_err(|e| e.to_string())
    });
    let app = mock_builder()
        .manage(state)
        .invoke_handler(specta_builder::<MockRuntime>().invoke_handler())
        .build(mock_context(noop_assets()))
        .expect("mock app");
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .expect("main window");
    Harness {
        app,
        window,
        events,
    }
}

impl Harness {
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

    /// 마지막 `wiki:changed` 알림
    fn last_changed(&self) -> Option<Value> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .rfind(|(e, _)| e == events::WIKI_CHANGED)
            .map(|(_, p)| p.clone())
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
    fs::write(d.join("wiki/INDEX.md"), "# 목차\n").unwrap();
    tmp
}

struct Opened {
    h: Harness,
    v: tempfile::TempDir,
    trash: tempfile::TempDir,
    dir: PathBuf,
    _data: tempfile::TempDir,
}

fn opened() -> Opened {
    let v = vault();
    let data = tempfile::tempdir().unwrap();
    let trash = tempfile::tempdir().unwrap();
    let h = harness(
        data.path(),
        v.path().to_path_buf(),
        trash.path().to_path_buf(),
    );
    let status = h.call("vault_open", json!({})).unwrap();
    assert_eq!(status["valid"], true, "{status}");
    let dir = PathBuf::from(status["vaultDir"].as_str().unwrap());
    Opened {
        h,
        v,
        trash,
        dir,
        _data: data,
    }
}

fn kind(err: &Value) -> &str {
    err["kind"].as_str().unwrap()
}

#[test]
fn without_a_vault_every_tree_command_says_no_vault() {
    let data = tempfile::tempdir().unwrap();
    let trash = tempfile::tempdir().unwrap();
    // 보관함을 열지 않는다
    let h = harness(
        data.path(),
        data.path().to_path_buf(),
        trash.path().to_path_buf(),
    );
    let calls = [
        (
            "vault_create_note",
            json!({ "folder": "", "name": null, "untitled": "t" }),
        ),
        (
            "vault_create_folder",
            json!({ "parent": "", "name": null, "newFolder": "f" }),
        ),
        (
            "vault_rename_entry",
            json!({ "rel": "a.md", "name": "b", "nameHasExt": false }),
        ),
        ("vault_move_entry", json!({ "rel": "a.md", "toFolder": "" })),
        ("vault_trash_entry", json!({ "rel": "a.md" })),
    ];
    for (cmd, args) in calls {
        let err = h.call(cmd, args).unwrap_err();
        assert_eq!(kind(&err), "no-vault", "{cmd}");
    }
}

#[test]
fn create_rename_move_and_tell_the_tree() {
    let o = opened();
    let made =
        o.h.call(
            "vault_create_note",
            json!({ "folder": "wiki", "name": null, "untitled": "제목 없음" }),
        )
        .unwrap();
    assert_eq!(made, json!("wiki/제목 없음.md"));
    assert!(o.dir.join("wiki/제목 없음.md").exists());
    assert_eq!(o.h.last_changed(), Some(json!(["wiki/제목 없음.md"])));

    let folder =
        o.h.call(
            "vault_create_folder",
            json!({ "parent": "wiki", "name": "기획", "newFolder": "새 폴더" }),
        )
        .unwrap();
    assert_eq!(folder, json!("wiki/기획"));
    assert!(o.dir.join("wiki/기획").is_dir());

    let renamed =
        o.h.call(
            "vault_rename_entry",
            json!({ "rel": "wiki/제목 없음.md", "name": "회의록", "nameHasExt": false }),
        )
        .unwrap();
    assert_eq!(renamed, json!("wiki/회의록.md"));
    assert_eq!(
        o.h.last_changed(),
        Some(json!(["wiki/제목 없음.md", "wiki/회의록.md"]))
    );

    let moved =
        o.h.call(
            "vault_move_entry",
            json!({ "rel": "wiki/회의록.md", "toFolder": "wiki/기획" }),
        )
        .unwrap();
    assert_eq!(moved, json!("wiki/기획/회의록.md"));
    assert!(o.dir.join("wiki/기획/회의록.md").exists());
    assert!(!o.dir.join("wiki/회의록.md").exists());
}

#[test]
fn refusals_come_as_kinds_and_touch_nothing() {
    let o = opened();
    let err =
        o.h.call(
            "vault_create_note",
            json!({ "folder": "../x", "name": null, "untitled": "t" }),
        )
        .unwrap_err();
    assert_eq!(
        err,
        json!({ "kind": "refused", "why": { "kind": "no-note-here" } })
    );

    let err =
        o.h.call(
            "vault_rename_entry",
            json!({ "rel": "wiki/INDEX.md", "name": "a/b", "nameHasExt": false }),
        )
        .unwrap_err();
    assert_eq!(
        err,
        json!({ "kind": "refused", "why": { "kind": "name-rule" } })
    );

    let err =
        o.h.call("vault_trash_entry", json!({ "rel": "raw/.gitkeep" }))
            .unwrap_err();
    assert_eq!(kind(&err), "refused");
    let err =
        o.h.call("vault_trash_entry", json!({ "rel": "wiki" }))
            .unwrap_err();
    assert_eq!(
        err,
        json!({ "kind": "refused", "why": { "kind": "top-locked" } })
    );

    let err =
        o.h.call(
            "vault_move_entry",
            json!({ "rel": "wiki/INDEX.md", "toFolder": "raw" }),
        )
        .unwrap_err();
    assert_eq!(
        err,
        json!({ "kind": "refused", "why": { "kind": "no-move-into-raw" } })
    );
    assert!(o.dir.join("wiki/INDEX.md").exists());
}

#[test]
fn trash_moves_the_entry_out_through_the_trash_not_a_delete() {
    let o = opened();
    let reply =
        o.h.call("vault_trash_entry", json!({ "rel": "wiki/INDEX.md" }))
            .unwrap();
    assert_eq!(reply, Value::Null);
    assert!(!o.dir.join("wiki/INDEX.md").exists());
    assert_eq!(
        fs::read_to_string(o.trash.path().join("INDEX.md")).unwrap(),
        "# 목차\n",
        "content survives in the trash"
    );
    assert_eq!(o.h.last_changed(), Some(json!(["wiki/INDEX.md"])));
    let _ = &o.v;
}

#[test]
fn rename_move_and_trash_refuse_while_the_ai_or_ingest_writes() {
    let o = opened();
    // AI 가 쓰는 중 — 활동 잠금
    let state = o.h.app.state::<AppState>();
    let guard = state.begin_activity(&o.dir, EditLock::Note).unwrap();
    let rename = json!({ "rel": "wiki/INDEX.md", "name": "x", "nameHasExt": false });
    let mv = json!({ "rel": "wiki/INDEX.md", "toFolder": "" });
    let trash = json!({ "rel": "wiki/INDEX.md" });
    assert_eq!(
        kind(&o.h.call("vault_rename_entry", rename.clone()).unwrap_err()),
        "ai-writing"
    );
    assert_eq!(
        kind(&o.h.call("vault_move_entry", mv.clone()).unwrap_err()),
        "ai-writing"
    );
    assert_eq!(
        kind(&o.h.call("vault_trash_entry", trash.clone()).unwrap_err()),
        "ai-writing"
    );
    drop(guard);

    // 위키 초안 만들기 잠금 파일
    fs::create_dir_all(o.dir.join(".locks")).unwrap();
    fs::write(o.dir.join(doki_vault::INGEST_LOCK), "").unwrap();
    assert_eq!(
        kind(&o.h.call("vault_rename_entry", rename.clone()).unwrap_err()),
        "ingest-writing"
    );
    assert_eq!(
        kind(&o.h.call("vault_move_entry", mv).unwrap_err()),
        "ingest-writing"
    );
    assert_eq!(
        kind(&o.h.call("vault_trash_entry", trash).unwrap_err()),
        "ingest-writing"
    );
    assert!(o.dir.join("wiki/INDEX.md").exists());

    // 잠금이 풀리면 된다
    fs::remove_file(o.dir.join(doki_vault::INGEST_LOCK)).unwrap();
    assert_eq!(
        o.h.call("vault_rename_entry", rename).unwrap(),
        json!("wiki/x.md")
    );
}

#[test]
fn rename_move_and_trash_each_leave_one_commit() {
    let o = opened();
    let g = git();
    let run = |args: &[&str]| g.run(&o.dir, args).unwrap();
    fs::write(o.dir.join("wiki/a.md"), "# A\n").unwrap();
    fs::create_dir_all(o.dir.join("private")).unwrap();
    fs::write(o.dir.join("private/secret.md"), "# 비밀\n").unwrap();
    fs::write(o.dir.join(".gitignore"), "private/\n").unwrap();
    run(&["init", "-q", "-b", "main"]);
    run(&["add", "-A"]);
    run(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@example.com",
        "commit",
        "-q",
        "-m",
        "init",
    ]);
    let subjects = || run(&["log", "--format=%s"]);
    let clean = || run(&["status", "--porcelain"]);

    o.h.call(
        "vault_rename_entry",
        json!({ "rel": "wiki/a.md", "name": "b", "nameHasExt": false }),
    )
    .unwrap();
    o.h.call(
        "vault_create_folder",
        json!({ "parent": "wiki", "name": "sub", "newFolder": "new" }),
    )
    .unwrap();
    o.h.call(
        "vault_move_entry",
        json!({ "rel": "wiki/b.md", "toFolder": "wiki/sub" }),
    )
    .unwrap();
    o.h.call("vault_trash_entry", json!({ "rel": "wiki/sub/b.md" }))
        .unwrap();
    // git 이 모르는 자리(무시하는 private/)는 커밋하지 않는다
    o.h.call(
        "vault_rename_entry",
        json!({ "rel": "private/secret.md", "name": "hidden", "nameHasExt": false }),
    )
    .unwrap();
    assert_eq!(
        subjects(),
        "edit: delete wiki/sub/b.md\nedit: move wiki/b.md -> wiki/sub/b.md\nedit: rename wiki/a.md -> wiki/b.md\ninit\n"
    );
    assert_eq!(clean(), "", "nothing is left for a later save");
    assert!(o.dir.join("private/hidden.md").exists());
}
