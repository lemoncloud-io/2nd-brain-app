//! 위키화 명령 — 한 번에 하나만 돈다. 진행은 `ingest:event` 로 흘린다(Electron 판 `ipc/ingest-handlers.ts`).
//! 실패는 종류로 돌려주고 문장은 렌더러 사전이 만든다. ui-hangul-ignore: 주석

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use doki_engine::oneshot::Job;
use doki_engine::{EngineEvent, Phase};
use doki_github::SyncFailure;
use doki_ingest::pipeline::{BoxFuture, DraftRunner, Emit, IngestHooks, run_pipeline};
use doki_ingest::prepare::{PreparedClipping, today};
use doki_ingest::queue::{QueueStatus, QueueStore, QueuedIngestItem};
use doki_ingest::{IngestFailure, IngestOutcome};
use doki_vault::{VaultKind, vault_kind_of};
use serde::Serialize;
use tauri::State;

use crate::commands::team::{blocking, publish};
use crate::engine::{EngineCli, EngineRun, create_engine, engine_cli_of, engine_status};
use crate::error::{CommandError, ErrorCode};
use crate::events;
use crate::state::{AppState, IngestRun};

/// 위키화 직전 팀 받기 상한 — 넘기면 받지 않은 채 묻는다(Electron 판 PRE_SYNC_TIMEOUT_MS)
const PRE_SYNC_TIMEOUT: Duration = Duration::from_secs(25);

/// 위키화 시작 결과 — 위키화가 돌았거나, 그 전에 멈췄다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(untagged)]
pub enum IngestStartOutcome {
    Ran(IngestOutcome),
    Stopped(BeforeIngest),
}

/// 위키화 전에 멈춘 이유 — 팀 것을 받지 못했으면 화면이 "받지 않고 진행/다시 받기" 를 고른다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum BeforeIngest {
    SyncNeeded { reason: SyncFailure },
}

impl From<IngestOutcome> for IngestStartOutcome {
    fn from(outcome: IngestOutcome) -> Self {
        Self::Ran(outcome)
    }
}

/// 팀 저장소가 달린 보관함이면 먼저 받는다 — 받지 못한 이유를 돌려준다(원격이 없으면 받지 않는다)
async fn receive_first(
    state: &AppState,
    vault: &Path,
) -> Result<Option<SyncFailure>, CommandError> {
    let ctx = state
        .sync_ctx(vault)
        .ok_or_else(|| CommandError::bare(ErrorCode::GitMissing))?;
    let emit = state.emitter();
    let sync = blocking(move || {
        ctx.sync(Some(PRE_SYNC_TIMEOUT), &|running| {
            if let Ok(value) = serde_json::to_value(running) {
                emit(events::SYNC_CHANGED, value);
            }
        })
    })
    .await?;
    publish(state, &vault.to_path_buf(), &sync);
    Ok(sync.error)
}

/// 초안은 자료당 1회·묶음 1회 읽기 전용 호출 — 파일 쓰기는 파이프라인이 코드로 한다
struct Runner<'s> {
    state: &'s AppState,
    run: Arc<IngestRun>,
    cli: EngineCli,
    vault: PathBuf,
}

impl DraftRunner for Runner<'_> {
    fn run<'a>(&'a self, prompt: &'a str, emit: &'a mut Emit<'_>) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let draft = Arc::new(create_engine(self.state, EngineRun::Draft, &self.cli));
            self.run.set_running(Some(Arc::clone(&draft)));
            // 엔진을 만들기 전에 온 취소 — 띄우지 않고 끝난다
            if self.run.is_canceled() {
                draft.cancel();
            }
            let job = Job {
                vault_dir: self.vault.clone(),
                prompt: prompt.to_string(),
            };
            draft.run(&job, emit).await;
        })
    }

    fn is_canceled(&self) -> bool {
        self.run.is_canceled()
    }
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or_default()
}

/// 마지막 실행 큐 기록 — 기록 실패는 위키화를 막지 않는다
struct QueueHooks<'a> {
    store: &'a QueueStore,
    vault: &'a Path,
    queue: Vec<QueuedIngestItem>,
}

impl QueueHooks<'_> {
    fn save(&self) {
        if let Err(err) = self.store.write(self.vault, &self.queue) {
            crate::doki_warn!("could not write the ingest record: {err}");
        }
    }
}

impl IngestHooks for QueueHooks<'_> {
    fn on_prepared(&mut self, clippings: &[PreparedClipping]) {
        let now = now_ms();
        self.queue = clippings
            .iter()
            .map(|c| QueuedIngestItem {
                clipping_name: c.clipping_name.clone(),
                raw_name: c.raw_name.clone(),
                sha: c.sha.clone(),
                status: QueueStatus::Pending,
                attempts: 1,
                updated_at: now,
            })
            .collect();
        self.save();
    }

    fn mark(&mut self, clipping_name: &str, status: QueueStatus) {
        let Some(item) = self
            .queue
            .iter_mut()
            .find(|i| i.clipping_name == clipping_name)
        else {
            return;
        };
        // 끝난 항목은 예외 경로의 failed/canceled 일괄 표시가 덮지 않는다
        if item.status.is_terminal()
            && matches!(status, QueueStatus::Failed | QueueStatus::Canceled)
        {
            return;
        }
        item.status = status;
        item.updated_at = now_ms();
        self.save();
    }
}

/// 위키화 한 번 — 끝날 때까지 기다린다. 팀 저장소가 달렸으면 먼저 받고(`skip_sync` 면 건너뛴다),
/// 받지 못하면 작업 브랜치를 만들기 전에 멈춘다(Electron 판 startIngest)
#[tauri::command]
#[specta::specta]
pub async fn ingest_start(
    state: State<'_, AppState>,
    skip_sync: Option<bool>,
) -> Result<IngestStartOutcome, CommandError> {
    let Some(vault) = state.vault_dir() else {
        return Ok(IngestOutcome::failed(IngestFailure::NoVault).into());
    };
    if vault_kind_of(&vault) != Some(VaultKind::Full) {
        return Ok(IngestOutcome::failed(IngestFailure::ReadOnlyFolder).into());
    }
    let git = state
        .git()
        .ok_or_else(|| CommandError::bare(ErrorCode::GitMissing))?;
    let state_ref: &AppState = &state;
    let mut emit = |event: EngineEvent| state_ref.emit(events::INGEST_EVENT, event);
    // 받기는 위키화 잠금 전에 — 잠금을 쥐면 받기가 바쁨으로 건너뛴다
    if !skip_sync.unwrap_or(false) && doki_github::remote::read_remote(git, &vault).is_some() {
        emit(EngineEvent::Phase {
            phase: Phase::Sync,
            progress: None,
        });
        if let Some(reason) = receive_first(state_ref, &vault).await? {
            return Ok(IngestStartOutcome::Stopped(BeforeIngest::SyncNeeded {
                reason,
            }));
        }
    }
    let (_activity, run) = match state.begin_ingest(&vault) {
        Ok(claimed) => claimed,
        Err(holder) => return Ok(IngestOutcome::failed(IngestFailure::Busy { holder }).into()),
    };
    // 묵은 기록(죽은 실행의 pending)은 새 실행이 덮는다
    if let Err(err) = state.ingest_queue().clear(&vault) {
        crate::doki_warn!("could not clear the ingest record: {err}");
    }
    emit(EngineEvent::Phase {
        phase: Phase::Engine,
        progress: None,
    });
    let cli = match engine_cli_of(&engine_status(state_ref).await) {
        Ok(cli) => cli,
        Err(err) => {
            return Ok(IngestOutcome::failed(IngestFailure::Cli {
                code: err.code_name(),
                detail: err.detail,
            })
            .into());
        }
    };
    emit(EngineEvent::Phase {
        phase: Phase::Write,
        progress: None,
    });
    let runner = Runner {
        state: state_ref,
        run: Arc::clone(&run),
        cli,
        vault: vault.clone(),
    };
    let mut hooks = QueueHooks {
        store: state_ref.ingest_queue(),
        vault: &vault,
        queue: Vec::new(),
    };
    let outcome = run_pipeline(git, &vault, &today(), &runner, &mut emit, &mut hooks).await;
    run.set_running(None);
    Ok(outcome.into())
}

/// 이 보관함의 위키화를 끊는다 — 보관함이 없거나 위키화가 돌지 않으면 아무것도 끊지 않는다
#[tauri::command]
#[specta::specta]
pub fn ingest_cancel(state: State<'_, AppState>) {
    let Some(vault) = state.vault_dir() else {
        return;
    };
    state.cancel_ingest(&vault);
}

/// 마지막 위키화의 항목별 상태 — 진행 중 죽으면 pending/processing 이 남는다
#[tauri::command]
#[specta::specta]
pub fn ingest_queue(state: State<'_, AppState>) -> Vec<QueuedIngestItem> {
    state
        .vault_dir()
        .map(|vault| state.ingest_queue().read(&vault))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clipping(name: &str) -> PreparedClipping {
        PreparedClipping {
            clipping_name: name.into(),
            raw_name: name.into(),
            sha: format!("sha-{name}"),
            ..PreparedClipping::default()
        }
    }

    #[test]
    fn finished_items_keep_their_status_when_the_run_ends_badly() {
        let data = tempfile::tempdir().unwrap();
        let vault = tempfile::tempdir().unwrap();
        let store = QueueStore::new(data.path());
        let mut hooks = QueueHooks {
            store: &store,
            vault: vault.path(),
            queue: Vec::new(),
        };
        hooks.on_prepared(&[clipping("a.md"), clipping("b.md")]);
        assert!(
            store
                .read(vault.path())
                .iter()
                .all(|i| i.status == QueueStatus::Pending && i.attempts == 1)
        );
        hooks.mark("a.md", QueueStatus::Done);
        hooks.mark("missing.md", QueueStatus::Done);
        for name in ["a.md", "b.md"] {
            hooks.mark(name, QueueStatus::Canceled);
        }
        let saved: Vec<(String, QueueStatus)> = store
            .read(vault.path())
            .into_iter()
            .map(|i| (i.clipping_name, i.status))
            .collect();
        assert_eq!(
            saved,
            vec![
                ("a.md".into(), QueueStatus::Done),
                ("b.md".into(), QueueStatus::Canceled)
            ]
        );
    }
}
