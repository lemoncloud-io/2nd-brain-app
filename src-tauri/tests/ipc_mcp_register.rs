//! "Claude 에 연결" 명령을 이름·인자로 불러 본다(AC-42) — 가짜 claude·임시 데스크톱 설정 파일로,
//! 기존 설정을 `.bak` 로 남기고 `doki` 항목만 더하며 다른 서버 항목을 지우지 않는지, 깨진 JSON 은 건드리지 않는지,
//! 앱이 바뀐 뒤 다음 실행이 등록된 실행 파일을 새 판으로 바꾸는지.
//! ui-hangul-ignore: 테스트
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use doki_cli::resolve::Env;
use doki_lib::{AppInfo, AppState, specta_builder};
use doki_settings::SettingsStore;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Manager, WebviewWindow, WebviewWindowBuilder};

struct Harness {
    app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    _tmp: tempfile::TempDir,
    root: PathBuf,
}

impl Harness {
    /// 보관함 하나·번들 서버 하나·홈 하나 — `extra` 는 환경에 더할 값
    fn new(open_vault: bool, extra: &[(&str, String)]) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        for dir in ["data", "home", "vault/wiki", "bundle"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        fs::write(root.join("vault/wiki/a.md"), "# A\n").unwrap();
        fs::write(root.join("bundle/doki-mcp"), b"server v1").unwrap();
        let mut env: Env = [
            (
                "HOME".to_string(),
                root.join("home").to_string_lossy().into_owned(),
            ),
            ("PATH".to_string(), "/usr/bin:/bin".to_string()),
        ]
        .into_iter()
        .collect();
        for (k, v) in extra {
            env.insert((*k).to_string(), v.clone());
        }
        let vault = open_vault.then(|| root.join("vault"));
        let state = AppState::new(
            SettingsStore::new(root.join("data")),
            AppInfo::current("0"),
            |_, _| {},
        )
        .with_base_env(env)
        .with_folder_picker(move || vault.clone())
        .with_mcp_server(Some(root.join("bundle/doki-mcp")));
        let app = mock_builder()
            .manage(state)
            .invoke_handler(specta_builder::<MockRuntime>().invoke_handler())
            .build(mock_context(noop_assets()))
            .expect("mock app");
        let window = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("main window");
        let h = Self {
            app,
            window,
            _tmp: tmp,
            root,
        };
        h.call("vault_open", json!({}));
        h
    }

    fn call(&self, cmd: &str, args: Value) -> Value {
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
        .unwrap_or_else(|err| panic!("{cmd} rejected: {err:?}"))
    }

    fn connect(&self, target: &str) -> Value {
        self.call("mcp_connect", json!({ "target": target }))
    }

    fn launcher(&self) -> PathBuf {
        self.root.join("data/mcp/doki-mcp")
    }

    fn vault(&self) -> PathBuf {
        self.root.join("vault")
    }
}

fn desktop(root_hint: &Path) -> PathBuf {
    root_hint.join("claude_desktop_config.json")
}

#[test]
fn desktop_settings_keep_other_servers_and_a_backup() {
    let cfg_dir = tempfile::tempdir().unwrap();
    let config = desktop(cfg_dir.path());
    let original =
        r#"{"theme":"dark","mcpServers":{"other":{"command":"/opt/other","args":["x"]}}}"#;
    fs::write(&config, original).unwrap();
    let h = Harness::new(
        true,
        &[(
            "DOKI_CLAUDE_DESKTOP_CONFIG",
            config.to_string_lossy().into_owned(),
        )],
    );

    let out = h.connect("claude-desktop");
    assert_eq!(
        out,
        json!({ "status": "connected", "target": "claude-desktop", "changed": true })
    );
    let saved: Value = serde_json::from_str(&fs::read_to_string(&config).unwrap()).unwrap();
    assert_eq!(saved["theme"], "dark");
    assert_eq!(
        saved["mcpServers"]["other"],
        json!({ "command": "/opt/other", "args": ["x"] })
    );
    assert_eq!(
        saved["mcpServers"]["doki"],
        json!({
            "command": h.launcher().to_string_lossy(),
            "args": ["--vault", h.vault().to_string_lossy()]
        })
    );
    let mut backup = config.as_os_str().to_owned();
    backup.push(".bak");
    assert_eq!(fs::read_to_string(PathBuf::from(backup)).unwrap(), original);
    // 실은 것은 번들 서버의 사본 — 앱을 옮겨도 등록 경로는 그대로다
    assert_eq!(fs::read(h.launcher()).unwrap(), b"server v1");
    assert_ne!(
        fs::metadata(h.launcher()).unwrap().permissions().mode() & 0o111,
        0
    );

    // 같은 등록을 다시 하면 바꾸지 않는다
    assert_eq!(
        h.connect("claude-desktop"),
        json!({ "status": "connected", "target": "claude-desktop", "changed": false })
    );

    // 다시 바꿔 다는 등록도 .bak 은 처음 원본 그대로 — 이미 고친 파일로 덮지 않는다
    let mut edited = saved.clone();
    edited["mcpServers"]["doki"] = json!({ "command": "/old/doki-mcp", "args": [] });
    fs::write(&config, edited.to_string()).unwrap();
    assert_eq!(h.connect("claude-desktop")["changed"], true);
    let mut backup = config.as_os_str().to_owned();
    backup.push(".bak");
    assert_eq!(fs::read_to_string(PathBuf::from(backup)).unwrap(), original);
}

#[test]
fn a_symlinked_desktop_settings_file_stays_a_link() {
    let cfg_dir = tempfile::tempdir().unwrap();
    let real = cfg_dir.path().join("dotfiles-claude.json");
    fs::write(&real, r#"{"mcpServers":{}}"#).unwrap();
    let config = desktop(cfg_dir.path());
    std::os::unix::fs::symlink(&real, &config).unwrap();
    let h = Harness::new(
        true,
        &[(
            "DOKI_CLAUDE_DESKTOP_CONFIG",
            config.to_string_lossy().into_owned(),
        )],
    );
    assert_eq!(h.connect("claude-desktop")["status"], "connected");
    assert!(
        fs::symlink_metadata(&config)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    let saved: Value = serde_json::from_str(&fs::read_to_string(&real).unwrap()).unwrap();
    assert!(saved["mcpServers"]["doki"].is_object());
}

#[test]
fn broken_desktop_settings_are_left_alone() {
    let cfg_dir = tempfile::tempdir().unwrap();
    let config = desktop(cfg_dir.path());
    fs::write(&config, "{ \"mcpServers\": { oops").unwrap();
    let h = Harness::new(
        true,
        &[(
            "DOKI_CLAUDE_DESKTOP_CONFIG",
            config.to_string_lossy().into_owned(),
        )],
    );
    let out = h.connect("claude-desktop");
    assert_eq!(out["status"], "failed", "{out}");
    assert_eq!(out["reason"]["kind"], "bad-config", "{out}");
    assert_eq!(
        fs::read_to_string(&config).unwrap(),
        "{ \"mcpServers\": { oops"
    );
    let mut backup = config.as_os_str().to_owned();
    backup.push(".bak");
    assert!(!PathBuf::from(backup).exists());

    // mcpServers 가 객체가 아니어도 건드리지 않는다
    fs::write(&config, r#"{"mcpServers":[1]}"#).unwrap();
    assert_eq!(h.connect("claude-desktop")["reason"]["kind"], "bad-config");
    assert_eq!(
        fs::read_to_string(&config).unwrap(),
        r#"{"mcpServers":[1]}"#
    );
}

#[test]
fn claude_code_gets_a_user_scope_server_through_its_cli() {
    let tools = tempfile::tempdir().unwrap();
    let log = tools.path().join("calls.log");
    let state = tools.path().join("registered");
    let claude = tools.path().join("claude");
    // 등록 상태를 파일로 쥐는 가짜 claude — 같은 이름이 있으면 add 를 거절한다(실제 CLI 문구)
    let fake = |add_broken: bool| {
        format!(
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo \"2.1.0 (Claude Code)\"; exit 0; fi\necho \"$@\" >> '{log}'\nif [ \"$2\" = \"remove\" ]; then [ -f '{st}' ] || exit 1; rm '{st}'; exit 0; fi\nif [ \"$2\" = \"add\" ]; then {broken}if [ -f '{st}' ]; then echo 'MCP server doki already exists in user config' >&2; exit 1; fi; touch '{st}'; exit 0; fi\nexit 2\n",
            log = log.display(),
            st = state.display(),
            broken = if add_broken {
                "echo 'unknown option --scope' >&2; exit 1; "
            } else {
                ""
            }
        )
    };
    fs::write(&claude, fake(false)).unwrap();
    fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
    let h = Harness::new(
        true,
        &[("CLAUDE_CLI_PATH", claude.to_string_lossy().into_owned())],
    );
    let add = format!(
        "mcp add --scope user doki -- {} --vault {}",
        h.launcher().display(),
        h.vault().display()
    );
    let remove = "mcp remove --scope user doki".to_string();
    let calls = || -> Vec<String> {
        let text = fs::read_to_string(&log).unwrap_or_default();
        fs::remove_file(&log).ok();
        text.lines().map(str::to_string).collect()
    };

    // 처음 — 더하기만
    let out = h.connect("claude-code");
    assert_eq!(
        out,
        json!({ "status": "connected", "target": "claude-code", "changed": true })
    );
    assert_eq!(calls(), std::slice::from_ref(&add));
    assert!(state.exists());

    // 이미 있으면 — 거절 뒤 지우고 다시
    let out = h.connect("claude-code");
    assert_eq!(out["status"], "connected", "{out}");
    assert_eq!(calls(), [add.clone(), remove.clone(), add.clone()]);
    assert!(state.exists());

    // add 가 다른 이유로 실패하면 쓰던 등록을 지우지 않고 원문과 함께 실패
    fs::write(&claude, fake(true)).unwrap();
    let out = h.connect("claude-code");
    assert_eq!(out["reason"]["kind"], "cli-failed", "{out}");
    assert!(
        out["reason"]["detail"]
            .as_str()
            .unwrap()
            .contains("unknown option"),
        "{out}"
    );
    assert_eq!(calls(), std::slice::from_ref(&add));
    assert!(state.exists(), "the working registration stays");
}

#[test]
fn no_vault_no_claude_and_no_bundled_server_are_reasons() {
    let h = Harness::new(false, &[]);
    assert_eq!(
        h.connect("claude-code"),
        json!({ "status": "failed", "reason": { "kind": "no-vault" } })
    );
    let h = Harness::new(true, &[]);
    assert_eq!(
        h.connect("claude-code"),
        json!({ "status": "failed", "reason": { "kind": "no-claude" } })
    );
    fs::remove_file(h.root.join("bundle/doki-mcp")).unwrap();
    assert_eq!(
        h.connect("claude-desktop"),
        json!({ "status": "failed", "reason": { "kind": "no-server" } })
    );
}

#[test]
fn the_next_launch_after_an_update_refreshes_the_registered_server() {
    let cfg_dir = tempfile::tempdir().unwrap();
    let config = desktop(cfg_dir.path());
    let h = Harness::new(
        true,
        &[(
            "DOKI_CLAUDE_DESKTOP_CONFIG",
            config.to_string_lossy().into_owned(),
        )],
    );
    let state = h.app.state::<AppState>();
    // 연결한 적 없으면 아무것도 만들지 않는다
    state.refresh_mcp_launcher();
    assert!(!h.launcher().exists());
    h.connect("claude-desktop");
    let registered: Value = serde_json::from_str(&fs::read_to_string(&config).unwrap()).unwrap();
    // 앱 업데이트 — 번들 서버가 바뀐다. 다음 실행이 같은 자리를 새 판으로 바꾸고 등록은 그대로 맞다
    fs::write(h.root.join("bundle/doki-mcp"), b"server v2").unwrap();
    state.refresh_mcp_launcher();
    assert_eq!(fs::read(h.launcher()).unwrap(), b"server v2");
    assert_eq!(
        registered["mcpServers"]["doki"]["command"],
        json!(h.launcher().to_string_lossy())
    );
}
