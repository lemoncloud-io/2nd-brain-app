//! 진단 명령을 이름·인자로 불러 본다(AC-26) — 내보낸 묶음에는 기록과 앱 요약만 있고, 토큰·홈·보관함 경로가 가려진다.
//! 개발자 모드는 묻고 나서 켜지고, Dock 배지는 팀 변경 받기 상태의 받을 수를 그대로 싣는다. ui-hangul-ignore: 테스트 주석·픽스처

use std::fs;
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use doki_cli::resolve::Env;
use doki_lib::{AppInfo, AppState, events, specta_builder};
use doki_settings::SettingsStore;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Manager, WebviewWindow, WebviewWindowBuilder};

const TOKEN: &str = "ghp_diagnosticsFakeToken0123456789abcd";
const MCP_SECRET: &str = "opaque-mcp-env-value-777";

#[derive(Default)]
struct Seen {
    saves: Vec<Value>,
    confirms: usize,
    opened: Vec<PathBuf>,
    devtools: usize,
    badges: Vec<Option<u32>>,
}

struct Harness {
    app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    seen: Arc<Mutex<Seen>>,
    data: PathBuf,
    home: PathBuf,
    vault: PathBuf,
    _tmp: tempfile::TempDir,
}

impl Harness {
    fn new(save_to: Option<PathBuf>, confirm: bool) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let data = root.join("data");
        let home = root.join("home");
        let vault = home.join("Documents").join("내 보관함");
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&vault).unwrap();
        fs::write(
            data.join("settings.json"),
            json!({
                "vaultDir": vault,
                "recentVaultDirs": [home.join("Documents").join("Old Brain")],
                "theme": "dark",
                "onboardingPurpose": "내 비밀 계획",
                "githubUser": { "login": "gh-someone" },
                "mcpServers": [{
                    "name": "notion", "kind": "stdio", "enabled": true,
                    "command": home.join("bin/notion-mcp"),
                    "args": [], "env": { "NOTION_TOKEN": MCP_SECRET }
                }]
            })
            .to_string(),
        )
        .unwrap();
        let env: Env = [("HOME".to_string(), home.to_string_lossy().into_owned())]
            .into_iter()
            .collect();
        let seen: Arc<Mutex<Seen>> = Arc::default();
        let (s1, s2, s3, s4, s5) = (
            Arc::clone(&seen),
            Arc::clone(&seen),
            Arc::clone(&seen),
            Arc::clone(&seen),
            Arc::clone(&seen),
        );
        let state = AppState::new(
            SettingsStore::new(&data),
            AppInfo::current("1.2.3"),
            |_, _| {},
        )
        .with_base_env(env)
        .with_save_picker(move |text| {
            s1.lock()
                .unwrap()
                .saves
                .push(json!({ "title": text.title, "fileName": text.file_name }));
            save_to.clone()
        })
        .with_confirm(move |_| {
            s2.lock().unwrap().confirms += 1;
            confirm
        })
        .with_open_path(move |dir| {
            s3.lock().unwrap().opened.push(dir.to_path_buf());
            if dir.is_dir() {
                Ok(())
            } else {
                Err("no such folder".into())
            }
        })
        .with_devtools(move || {
            s4.lock().unwrap().devtools += 1;
            Ok(())
        })
        .with_badge(move |count| s5.lock().unwrap().badges.push(count));
        let app = mock_builder()
            .manage(state)
            .invoke_handler(specta_builder::<MockRuntime>().invoke_handler())
            .build(mock_context(noop_assets()))
            .expect("mock app");
        let window = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("main window");
        Self {
            app,
            window,
            seen,
            data,
            home,
            vault,
            _tmp: tmp,
        }
    }

    fn invoke(&self, cmd: &str, args: Value) -> Result<Value, Value> {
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

    fn call(&self, cmd: &str, args: Value) -> Value {
        self.invoke(cmd, args)
            .unwrap_or_else(|err| panic!("{cmd} failed: {err:?}"))
    }

    fn state(&self) -> tauri::State<'_, AppState> {
        self.app.state::<AppState>()
    }

    fn settings(&self) -> Value {
        serde_json::from_str(&fs::read_to_string(self.data.join("settings.json")).unwrap()).unwrap()
    }
}

fn unzip(path: &PathBuf) -> Vec<(String, String)> {
    let bytes = fs::read(path).unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).expect("zip");
    let mut out = Vec::new();
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).unwrap();
        let mut text = String::new();
        file.read_to_string(&mut text).unwrap();
        out.push((file.name().unwrap().into_owned(), text));
    }
    out.sort();
    out
}

fn save_text() -> Value {
    json!({ "text": { "title": "Save diagnostics", "fileName": "doki-diagnostics-20261201-040000.zip" } })
}

#[test]
fn the_exported_bundle_has_only_masked_logs_and_a_summary() {
    let tmp = tempfile::tempdir().unwrap();
    let out = fs::canonicalize(tmp.path()).unwrap().join("diag.zip");
    let h = Harness::new(Some(out.clone()), false);
    let vault = h.vault.to_string_lossy().into_owned();
    let home = h.home.to_string_lossy().into_owned();

    // 앱이 남긴 줄 — 보관함 경로·토큰·MCP env 값이 섞여 있다
    let logger = Arc::clone(h.state().diag().logger());
    logger.warn(
        "sync",
        &format!("push {vault} failed: Authorization: Bearer {TOKEN}"),
    );
    logger.info(
        "chat",
        &format!("spawn claude with NOTION_TOKEN {MCP_SECRET}"),
    );
    h.call(
        "diagnostics_report_error",
        json!({ "report": {
            "level": "error",
            "message": format!("render failed\nfor {vault}/wiki/회사.md token={TOKEN}"),
            "stack": format!("Error: boom\n    at {home}/app.js:1")
        }}),
    );
    // 모양이 이상한 보고도 받는다 — 칸이 없으면 "(no message)"
    h.call("diagnostics_report_error", json!({ "report": {} }));

    let saved = h.call("diagnostics_export", save_text());
    assert_eq!(saved, json!(out.to_string_lossy()));
    assert_eq!(
        h.seen.lock().unwrap().saves,
        [
            json!({ "title": "Save diagnostics", "fileName": "doki-diagnostics-20261201-040000.zip" })
        ]
    );
    assert!(!out.with_file_name("diag.zip.partial").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&out).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    let files = unzip(&out);
    let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["diagnostics.json", "main.log"]);
    for (name, text) in &files {
        for leaked in [
            TOKEN,
            MCP_SECRET,
            vault.as_str(),
            home.as_str(),
            "내 보관함",
            "Old Brain",
            "내 비밀 계획",
            "gh-someone",
            "notion-mcp",
        ] {
            assert!(!text.contains(leaked), "{leaked} in {name}:\n{text}");
        }
    }
    let log = &files[1].1;
    assert!(
        log.contains("[warn] [sync] push <vault> failed: Authorization: Bearer [REDACTED]"),
        "{log}"
    );
    assert!(
        log.contains(
            "[error] [renderer] render failed\\nfor <vault>/wiki/회사.md token=[REDACTED]"
        ),
        "{log}"
    );
    assert!(log.contains("at ~/app.js:1"), "{log}");
    assert!(log.contains("[error] [renderer] (no message)"), "{log}");
    let info: Value = serde_json::from_str(&files[0].1).unwrap();
    assert_eq!(info["app"]["version"], "1.2.3");
    assert_eq!(info["settings"]["hasVault"], true);
    assert_eq!(info["settings"]["recentVaultCount"], 1);
    assert_eq!(info["settings"]["theme"], "dark");
    assert_eq!(
        info["settings"]["mcpServers"],
        json!([{ "name": "notion", "kind": "stdio", "enabled": true }])
    );
    assert_eq!(info["logs"][0]["name"], "main.log");
    assert_eq!(info["developerMode"], false);
}

#[test]
fn a_canceled_save_writes_nothing() {
    let h = Harness::new(None, false);
    assert_eq!(h.call("diagnostics_export", save_text()), Value::Null);
    assert_eq!(h.seen.lock().unwrap().saves.len(), 1);
}

#[test]
fn developer_mode_turns_on_only_after_asking_and_unlocks_the_developer_tools() {
    let refused = Harness::new(None, false);
    let confirm = json!({ "title": "t", "detail": "d", "confirm": "on", "cancel": "no" });
    let state = refused.call(
        "diagnostics_set_developer_mode",
        json!({ "on": true, "confirm": confirm }),
    );
    assert_eq!(
        state,
        json!({ "developerMode": false, "traceStartedAt": null })
    );
    assert_eq!(refused.seen.lock().unwrap().confirms, 1);
    assert!(refused.settings().get("developerMode").is_none());
    let off = refused
        .invoke("diagnostics_open_devtools", json!({}))
        .unwrap_err();
    assert_eq!(off["code"], "developer-mode-off");
    assert_eq!(refused.seen.lock().unwrap().devtools, 0);

    let h = Harness::new(None, true);
    let logger = Arc::clone(h.state().diag().logger());
    logger.debug("main", "hidden before developer mode");
    let state = h.call(
        "diagnostics_set_developer_mode",
        json!({ "on": true, "confirm": confirm }),
    );
    assert_eq!(state["developerMode"], true);
    assert_eq!(h.settings()["developerMode"], true);
    assert_eq!(
        h.call("diagnostics_get_state", json!({}))["developerMode"],
        true
    );
    logger.debug("main", "visible in developer mode");
    h.call("diagnostics_open_devtools", json!({}));
    assert_eq!(h.seen.lock().unwrap().devtools, 1);
    // 끌 때는 묻지 않는다
    let state = h.call(
        "diagnostics_set_developer_mode",
        json!({ "on": false, "confirm": confirm }),
    );
    assert_eq!(state["developerMode"], false);
    assert_eq!(h.seen.lock().unwrap().confirms, 1);
    assert_eq!(h.settings()["developerMode"], false);
    let log = fs::read_to_string(h.data.join("logs/main.log")).unwrap();
    assert!(!log.contains("hidden before developer mode"));
    assert!(log.contains("visible in developer mode"));
    assert!(log.contains("developer mode on") && log.contains("developer mode off"));
}

#[test]
fn the_dock_badge_follows_the_behind_count_on_every_sync_path() {
    let h = Harness::new(None, false);
    let state = h.state();
    state.emit(
        events::SYNC_CHANGED,
        json!({ "behind": 3, "running": false }),
    );
    // 명령·받기 진행은 emitter 를 복제해 낸다 — 같은 길을 지난다
    (state.emitter())(
        events::SYNC_CHANGED,
        json!({ "behind": 0, "running": false }),
    );
    state.emit(events::LINT_AI_EVENT, json!({ "behind": 9 }));
    state.emit(events::SYNC_CHANGED, json!({ "running": true }));
    assert_eq!(h.seen.lock().unwrap().badges, [Some(3), None]);
}

#[test]
fn the_logs_folder_is_made_before_it_is_opened() {
    let h = Harness::new(None, false);
    assert_eq!(h.call("diagnostics_open_logs_folder", json!({})), "");
    let opened = h.seen.lock().unwrap().opened.clone();
    assert_eq!(opened, [h.data.join("logs")]);
    assert!(h.data.join("logs").is_dir());
}

#[test]
fn closing_the_window_hides_it_on_a_mac_until_quit_starts() {
    let h = Harness::new(None, false);
    let state = h.state();
    assert_eq!(state.hides_on_close(), cfg!(target_os = "macos"));
    state.quit_started();
    assert!(!state.hides_on_close());
}
