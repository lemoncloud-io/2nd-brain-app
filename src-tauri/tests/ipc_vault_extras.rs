//! 시작 체크리스트·트리 배지·기본 줄기 되돌리기·새 창 열기 명령을 이름·인자로 불러 본다(AC-50).
//! 새 창은 실제 프로세스를 띄우지 않고 주입한 훅이 받은 폴더를 기록한다. ui-hangul-ignore: 테스트 주석

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use doki_git::{Git, GitRuntime, SpawnOpts, host_target};
use doki_lib::commands::vault::resume_launched;
use doki_lib::{AppInfo, AppState, events, specta_builder};
use doki_settings::SettingsStore;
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
    let empty = std::env::temp_dir().join("doki-ipc-vault-extras-empty.gitconfig");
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

struct Harness {
    _app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    events: Seen,
    /// 다음 폴더 고르기가 돌려줄 폴더 — None 이면 취소
    pick: Arc<Mutex<Option<PathBuf>>>,
    /// 새 창으로 띄우라고 받은 폴더들
    spawned: Arc<Mutex<Vec<PathBuf>>>,
}

fn harness(data: &Path, spawn_fails: bool) -> Harness {
    let events: Seen = Arc::default();
    let seen = events.clone();
    let pick: Arc<Mutex<Option<PathBuf>>> = Arc::default();
    let picker = pick.clone();
    let spawned: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
    let recorder = spawned.clone();
    let state = AppState::new(
        SettingsStore::new(data),
        AppInfo::current("0"),
        move |event, payload| seen.lock().unwrap().push((event.to_string(), payload)),
    )
    .with_git(Some(git()))
    .with_folder_picker(move || picker.lock().unwrap().clone())
    .with_spawn_window(move |dir| {
        if spawn_fails {
            return Err("spawn refused".into());
        }
        recorder.lock().unwrap().push(dir.to_path_buf());
        Ok(())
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
        _app: app,
        window,
        events,
        pick,
        spawned,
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

    fn pick(&self, dir: Option<&Path>) {
        *self.pick.lock().unwrap() = dir.map(Path::to_path_buf);
    }

    fn open(&self, dir: &Path) -> Value {
        self.pick(Some(dir));
        self.call("vault_open", json!({})).unwrap()
    }

    fn wiki_changed_count(&self) -> usize {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| e == events::WIKI_CHANGED)
            .count()
    }
}

fn run(git: &Git, dir: &Path, args: &[&str]) -> String {
    git.run(dir, args).unwrap().trim().to_string()
}

fn net(git: &Git, dir: &Path, args: &[&str]) {
    git.spawn(dir, args, &SpawnOpts::default()).unwrap();
}

fn commit_all(git: &Git, dir: &Path, message: &str) {
    run(git, dir, &["add", "-A"]);
    run(
        git,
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
    );
}

/// 뼈대 full 보관함 + 첫 커밋(main)
fn full_vault(git: &Git) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let d = fs::canonicalize(tmp.path()).unwrap();
    for dir in ["wiki", "raw", "Clippings", "templates"] {
        fs::create_dir_all(d.join(dir)).unwrap();
        fs::write(d.join(dir).join(".gitkeep"), "").unwrap();
    }
    fs::write(d.join("VAULT_RULES.md"), "# rules\n").unwrap();
    fs::write(d.join("wiki/INDEX.md"), "# 목차\n").unwrap();
    run(git, &d, &["init", "-q", "-b", "main"]);
    commit_all(git, &d, "chore: create vault");
    tmp
}

#[test]
fn without_a_vault_the_extras_answer_with_empty_values() {
    let data = tempfile::tempdir().unwrap();
    let h = harness(data.path(), false);
    assert_eq!(h.call("vault_get_journey", json!({})).unwrap(), Value::Null);
    assert_eq!(h.call("vault_get_changes", json!({})).unwrap(), json!({}));
    assert_eq!(
        h.call("vault_restore", json!({ "confirmed": true }))
            .unwrap(),
        json!({ "status": "refused", "reason": { "kind": "no-vault" } })
    );
}

#[test]
fn a_generic_folder_has_no_checklist_and_cannot_be_restored() {
    let data = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("메모.md"), "# 메모\n").unwrap();
    let h = harness(data.path(), false);
    let status = h.open(folder.path());
    assert_eq!(status["kind"], "generic", "{status}");
    assert_eq!(h.call("vault_get_journey", json!({})).unwrap(), Value::Null);
    assert_eq!(
        h.call("vault_restore", json!({ "confirmed": true }))
            .unwrap(),
        json!({ "status": "refused", "reason": { "kind": "read-only-folder" } })
    );
    // git 기록이 없는 폴더의 배지는 비어 있다 — 오류가 아니다
    assert_eq!(h.call("vault_get_changes", json!({})).unwrap(), json!({}));
}

#[test]
fn journey_and_changes_follow_the_vault_record() {
    let git = git();
    let data = tempfile::tempdir().unwrap();
    let v = full_vault(&git);
    let h = harness(data.path(), false);
    assert_eq!(h.open(v.path())["valid"], true);

    assert_eq!(
        h.call("vault_get_journey", json!({})).unwrap(),
        json!({ "clippings": 0, "ingested": false, "merged": false })
    );
    // 열면서 방향 문서(purpose.md)를 채운다 — 아직 저장 전이라 새 파일이다
    assert_eq!(
        h.call("vault_get_changes", json!({})).unwrap(),
        json!({ "purpose.md": "new" })
    );
    commit_all(&git, v.path(), "chore: purpose");
    assert_eq!(h.call("vault_get_changes", json!({})).unwrap(), json!({}));

    fs::write(v.path().join("Clippings/note.md"), "# note\n").unwrap();
    fs::write(v.path().join("wiki/INDEX.md"), "# 목차\n\n고침\n").unwrap();
    assert_eq!(
        h.call("vault_get_journey", json!({})).unwrap(),
        json!({ "clippings": 1, "ingested": false, "merged": false })
    );
    assert_eq!(
        h.call("vault_get_changes", json!({})).unwrap(),
        json!({ "Clippings/note.md": "new", "wiki/INDEX.md": "changed" })
    );
}

#[test]
fn restore_asks_first_then_moves_home_and_tells_the_screen() {
    let git = git();
    let data = tempfile::tempdir().unwrap();
    let v = full_vault(&git);
    let dir = v.path().to_path_buf();
    // 팀 저장소(로컬 bare)에 main 과 다른 도구의 브랜치를 올려 둔다
    let bare = tempfile::tempdir().unwrap();
    run(&git, bare.path(), &["init", "-q", "--bare", "-b", "main"]);
    let bare_path = bare.path().to_string_lossy().into_owned();
    run(&git, &dir, &["remote", "add", "origin", &bare_path]);
    net(&git, &dir, &["push", "-q", "-u", "origin", "main"]);
    run(&git, &dir, &["switch", "-q", "-c", "ingest/promote"]);
    fs::write(dir.join("wiki/promoted.md"), "# 올린 문서\n").unwrap();
    commit_all(&git, &dir, "work on promote");
    net(
        &git,
        &dir,
        &["push", "-q", "-u", "origin", "ingest/promote"],
    );
    fs::write(dir.join("Clippings/draft.md"), "# 앱에서 쓴 글\n").unwrap();
    commit_all(&git, &dir, "edit: draft");
    // 저장 안 한 편집도 있다
    fs::write(dir.join("wiki/INDEX.md"), "# 목차\n\n고침\n").unwrap();

    let h = harness(data.path(), false);
    assert_eq!(h.open(&dir)["valid"], true);
    let changed_before = h.wiki_changed_count();
    let head = run(&git, &dir, &["rev-parse", "HEAD"]);
    let status = run(&git, &dir, &["status", "--porcelain"]);

    // 확인 없이는 아무것도 바뀌지 않는다
    let preview = h
        .call("vault_restore", json!({ "confirmed": false }))
        .unwrap();
    assert_eq!(
        preview,
        json!({
            "status": "confirm",
            "carried": ["Clippings/draft.md", "wiki/INDEX.md"],
            "awaiting": ["wiki/promoted.md"]
        })
    );
    assert_eq!(
        run(&git, &dir, &["branch", "--show-current"]),
        "ingest/promote"
    );
    assert_eq!(run(&git, &dir, &["rev-parse", "HEAD"]), head);
    assert_eq!(run(&git, &dir, &["status", "--porcelain"]), status);
    assert_eq!(h.wiki_changed_count(), changed_before);

    // 확인하면 기본 줄기로 — 문서 목록이 다시 읽도록 알린다
    let done = h
        .call("vault_restore", json!({ "confirmed": true }))
        .unwrap();
    assert_eq!(done["status"], "done", "{done}");
    assert_eq!(run(&git, &dir, &["branch", "--show-current"]), "main");
    assert!(dir.join("Clippings/draft.md").exists());
    assert!(!dir.join("wiki/promoted.md").exists());
    assert!(h.wiki_changed_count() > changed_before);

    // 이미 기본 줄기 위면 할 일이 없다
    assert_eq!(
        h.call("vault_restore", json!({ "confirmed": false }))
            .unwrap(),
        json!({ "status": "done", "carried": [], "awaiting": [] })
    );
}

#[test]
fn open_in_a_new_window_checks_the_folder_records_it_and_launches() {
    let git = git();
    let data = tempfile::tempdir().unwrap();
    let first = full_vault(&git);
    let second = full_vault(&git);
    let h = harness(data.path(), false);
    assert_eq!(h.open(first.path())["valid"], true);

    // 고르기를 취소하면 아무 일도 없다
    h.pick(None);
    assert_eq!(
        h.call("vault_open_in_new_window", json!({})).unwrap(),
        json!({ "status": "cancelled" })
    );
    assert!(h.spawned.lock().unwrap().is_empty());

    // 폴더가 아닌 것은 현재 창 열기와 같은 사유로 거절한다 — 띄우지도 기록하지도 않는다
    let missing = data.path().join("없는 폴더");
    h.pick(Some(&missing));
    let refused = h.call("vault_open_in_new_window", json!({})).unwrap();
    assert_eq!(refused["status"], "not-vault", "{refused}");
    assert_eq!(refused["dir"], missing.to_string_lossy().as_ref());
    assert!(!refused["missing"].as_array().unwrap().is_empty());
    assert!(h.spawned.lock().unwrap().is_empty());

    // 성공 — 띄우라는 요청이 가고 최근 목록에 기록된다. 지금 창의 보관함은 그대로다
    h.pick(Some(second.path()));
    assert_eq!(
        h.call("vault_open_in_new_window", json!({})).unwrap(),
        json!({ "status": "opened" })
    );
    let spawned = h.spawned.lock().unwrap().clone();
    assert_eq!(spawned.len(), 1);
    assert_eq!(
        fs::canonicalize(&spawned[0]).unwrap(),
        fs::canonicalize(second.path()).unwrap()
    );
    let status = h.call("vault_get_status", json!({})).unwrap();
    assert_eq!(
        fs::canonicalize(status["vaultDir"].as_str().unwrap()).unwrap(),
        fs::canonicalize(first.path()).unwrap()
    );
    let recents: Vec<PathBuf> = status["recentVaults"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| fs::canonicalize(r.as_str().unwrap()).unwrap())
        .collect();
    assert_eq!(recents.len(), 2, "{status}");
    // 새 창으로 연 보관함이 맨 앞, 지금 보관함은 마지막 보관함 그대로
    assert_eq!(
        recents[0],
        fs::canonicalize(second.path()).unwrap(),
        "{status}"
    );
}

#[test]
fn a_failed_launch_is_reported_and_not_recorded() {
    let git = git();
    let data = tempfile::tempdir().unwrap();
    let first = full_vault(&git);
    let second = full_vault(&git);
    let h = harness(data.path(), true);
    assert_eq!(h.open(first.path())["valid"], true);
    h.pick(Some(second.path()));
    assert_eq!(
        h.call("vault_open_in_new_window", json!({})).unwrap(),
        json!({ "status": "spawn-failed", "detail": "spawn refused" })
    );
    let status = h.call("vault_get_status", json!({})).unwrap();
    let recents = status["recentVaults"].as_array().unwrap();
    assert_eq!(recents.len(), 1, "{status}");
}

#[test]
fn a_launch_folder_is_used_only_when_it_is_a_vault() {
    let git = git();
    let data = tempfile::tempdir().unwrap();
    let first = full_vault(&git);
    let second = full_vault(&git);
    let plain = tempfile::tempdir().unwrap();
    let canon = |p: &Path| fs::canonicalize(p).unwrap();
    assert_eq!(
        harness(data.path(), false).open(first.path())["valid"],
        true
    );

    // 열 수 없는 자리(폴더가 아닌 파일)를 인자로 받으면 무시하고 마지막 보관함을 연다
    let not_dir = plain.path().join("note.txt");
    fs::write(&not_dir, "x").unwrap();
    let h = harness(data.path(), false);
    let state = h._app.state::<AppState>();
    resume_launched(&state, Some(not_dir));
    assert_eq!(canon(&state.vault_dir().unwrap()), canon(first.path()));

    // 보관함이면 그것을 열고 설정의 마지막 보관함은 그대로다
    let h = harness(data.path(), false);
    let state = h._app.state::<AppState>();
    resume_launched(&state, Some(second.path().to_path_buf()));
    assert_eq!(canon(&state.vault_dir().unwrap()), canon(second.path()));
    let status = h.call("vault_get_status", json!({})).unwrap();
    let last = SettingsStore::new(data.path()).load().vault_dir().unwrap();
    assert_eq!(canon(&last), canon(first.path()), "{status}");
}
