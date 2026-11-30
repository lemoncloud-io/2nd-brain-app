//! 문제 해결 명령(Electron 판 ipc/diagnostics-handlers.ts) — 렌더러 오류 기록, 기록 폴더 열기, 진단 정보 내보내기, 개발자 모드.
//! 성능 기록(contentTracing)·프로세스 사용량은 Chromium 기능이라 Tauri 판에 없다(어댑터가 not-ported 로 둔다). ui-hangul-ignore: 주석

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

use doki_diagnostics::{
    RendererReport, build_zip, mcp_secret_values, now_iso, pick_settings, read_logs,
    remember_secrets,
};
use serde_json::{Value, json};
use tauri::State;

use crate::diag::{ConfirmText, DiagnosticsState, SaveText};
use crate::error::{CommandError, ErrorCode};
use crate::state::AppState;

/// 렌더러에서 난 오류 한 건 — main 이 거르고 가린 뒤 main.log 에 [renderer] 로 남긴다
#[tauri::command(async)]
#[specta::specta]
pub fn diagnostics_report_error(state: State<'_, AppState>, report: RendererReport) {
    state.diag().report(&report);
}

/// 기록 폴더를 연다 — 아직 한 줄도 안 썼어도 폴더는 있게 만든다. 실패면 원문, 아니면 빈 글
#[tauri::command(async)]
#[specta::specta]
pub fn diagnostics_open_logs_folder(state: State<'_, AppState>) -> String {
    let dir = state.diag().logger().file().dir().to_path_buf();
    let opened = fs::create_dir_all(&dir)
        .map_err(|err| err.to_string())
        .and_then(|()| state.open_path(&dir));
    match opened {
        Ok(()) => String::new(),
        Err(err) => {
            state
                .diag()
                .logger()
                .warn("main", &format!("open logs folder failed: {err}"));
            err
        }
    }
}

/// 묶음의 앱·설정 요약 — 설정은 허용 목록만, 보관함 경로는 기록 본문에서도 <vault> 로
fn collect_bundle(state: &AppState) -> io::Result<Vec<u8>> {
    let diag = state.diag();
    let settings = state.load_settings();
    // 기록을 쓴 뒤에 설정에 넣은 비밀도 묶음에서 가린다
    remember_secrets(mcp_secret_values(settings.mcp_servers_raw()));
    let (logs, unreadable) = read_logs(&diag.logger().file().files());
    let home = diag.logger().home();
    let settings_existed = state.settings().file().is_file();
    let picked = if settings_existed && settings.as_map().is_empty() {
        json!({ "error": "settings.json unreadable" })
    } else {
        pick_settings(&settings, home)
    };
    let mut vaults: Vec<String> = settings
        .as_map()
        .get("vaultDir")
        .and_then(Value::as_str)
        .map(str::to_string)
        .into_iter()
        .chain(settings.recent_vault_dirs())
        .collect();
    if let Some(open) = state.vault_dir() {
        vaults.push(open.to_string_lossy().into_owned());
    }
    let info = json!({
        "generatedAt": now_iso(),
        "app": {
            "version": state.info().version,
            "packaged": !cfg!(debug_assertions),
            "uptimeSeconds": diag.uptime_seconds(),
        },
        "system": {
            "platform": state.info().platform,
            "arch": std::env::consts::ARCH,
            "os": std::env::consts::OS,
            "shell": state.info().electron_version,
        },
        // settings.json 이 있는데 못 읽었으면 그 사실을 남긴다 — 그것이 문제의 원인일 수 있다
        "settings": picked,
        "logs": logs.iter().map(|l| json!({ "name": l.name, "bytes": l.bytes.len() })).collect::<Vec<_>>(),
        "logsUnreadable": unreadable.iter().map(|(name, error)| json!({ "name": name, "error": error })).collect::<Vec<_>>(),
        // 기록 파일이 쉬는 동안(디스크 가득·잠김) 버린 줄 — 0 이 아니면 최근 기록이 비어 있다
        "logsDropped": diag.logger().file().dropped(),
        "developerMode": diag.developer_mode(),
    });
    build_zip(&logs, &info, home, &vaults)
}

/// 옆 이름에 다 쓴 뒤 바꾼다 — 쓰다 실패해도 사용자가 고른 자리에 반쪽 파일이 남지 않는다
fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let partial = path.with_file_name(format!("{name}.partial"));
    let written = (|| {
        let mut options = OpenOptions::new();
        options.create(true).write(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&partial)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&partial, path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&partial);
    }
    written
}

/// 진단 정보(기록 + 앱·설정 요약 zip)를 저장 창으로 고른 곳에 쓴다 — 저장한 경로, 취소면 null. 쓰기 실패는 export-failed
#[tauri::command(async)]
#[specta::specta]
pub fn diagnostics_export(
    state: State<'_, AppState>,
    text: SaveText,
) -> Result<Option<String>, CommandError> {
    let diag = state.diag();
    let Some(_one) = diag.try_export() else {
        return Ok(None);
    };
    let Some(path) = state.pick_save(&text) else {
        return Ok(None);
    };
    let failed = |err: io::Error| {
        diag.logger()
            .warn("main", &format!("diagnostics export failed: {err}"));
        CommandError::new(ErrorCode::ExportFailed, err)
    };
    let bytes = collect_bundle(&state).map_err(failed)?;
    write_private(&path, &bytes).map_err(failed)?;
    diag.logger()
        .info("main", &format!("diagnostics exported {}", path.display()));
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command(async)]
#[specta::specta]
pub fn diagnostics_get_state(state: State<'_, AppState>) -> DiagnosticsState {
    state.diag().state()
}

/// 켜면 상세 기록(debug)·개발자 도구가 열린다 — 켜기 전에 묻고, 취소면 꺼진 상태를 돌려준다. 저장 실패는 settings-write
#[tauri::command(async)]
#[specta::specta]
pub fn diagnostics_set_developer_mode(
    state: State<'_, AppState>,
    on: bool,
    confirm: ConfirmText,
) -> Result<DiagnosticsState, CommandError> {
    let diag = state.diag();
    if on && !diag.developer_mode() && !state.confirm(&confirm) {
        return Ok(diag.state());
    }
    state.update_settings(|settings| settings.set_developer_mode(on))?;
    diag.set_developer(on);
    diag.logger().info(
        "main",
        &format!("developer mode {}", if on { "on" } else { "off" }),
    );
    Ok(diag.state())
}

/// 개발자 모드일 때만 — 렌더러가 버튼을 숨긴 것만 믿지 않는다
#[tauri::command(async)]
#[specta::specta]
pub fn diagnostics_open_devtools(state: State<'_, AppState>) -> Result<(), CommandError> {
    if !state.diag().developer_mode() {
        return Err(CommandError::bare(ErrorCode::DeveloperModeOff));
    }
    state
        .open_devtools()
        .map_err(|err| CommandError::new(ErrorCode::DevtoolsFailed, err))
}
