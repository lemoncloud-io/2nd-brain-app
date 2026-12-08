//! 보관함이 선언한 도구 열기 — 입력칸 "열기" 단추(`launch_open` 명령)와 채팅 AI 의 doki-mcp `launch` 도구(보관함별 소켓)
//! 두 입구가 같은 `Launcher::open` 을 지난다: 이미 떠 있으면 탭만 → 검사 → 프로그램 찾기 → 확인(지문이 기록과 다를 때만) →
//! 띄우기 → 포트 대기 → 웹 탭. 단계는 `launch:event` 로 렌더러에 알리고, 확인 답은 `launch_answer` 로 돌아온다.
//! 확인은 엔진 승인 설정과 무관하다 — Codex 가 MCP 도구를 미리 허용해도 보관함 코드는 여기서 멈춘다.
//! Rust 는 화면 문장을 만들지 않는다 — 실패는 종류(kind)만. ui-hangul-ignore: 개발자 주석

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use doki_cli::resolve::{Env, resolve_program};
use doki_launch::run::{ChildState, Wait, log_tail, port_open, spawn, wait_port};
use doki_launch::socket::{Closed, Reply, Request, SOCKET_ENV, bind, serve, socket_path};
use doki_launch::trust::TrustStore;
use doki_launch::{Prepared, Problem, Run, fingerprint, is_local_url, load, prepare};
use serde::Serialize;
use specta::Type;
use tokio::sync::oneshot;

use doki_engine::mcp::{McpKind, McpServer};

use crate::state::Emit;

/// 채팅 세션에 싣는 보관함 도구 서버 이름 — 사용자가 같은 이름의 MCP 서버를 두었으면 그쪽이 이긴다
pub const CHAT_SERVER_NAME: &str = "doki-tools";

/// 첫 실행(의존성 설치·빌드)까지 덮는 포트 대기 상한
pub const PORT_WAIT: Duration = Duration::from_secs(15 * 60);
/// 확인 화면에 답이 없으면 거절로 본다
pub const CONFIRM_WAIT: Duration = Duration::from_secs(5 * 60);
const LOG_TAIL_LINES: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LaunchPhase {
    /// 사용자 확인을 기다린다 — 렌더러가 대화상자를 띄우고 `launch_answer` 로 답한다
    Confirm,
    Starting,
    /// 주소가 응답한다 — 렌더러가 웹 탭을 연다
    Ready,
    Declined,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LaunchOrigin {
    /// 입력칸 "열기" 단추
    Button,
    /// 채팅 AI 의 MCP 도구
    Agent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LaunchEvent {
    pub request_id: u32,
    pub phase: LaunchPhase,
    pub origin: LaunchOrigin,
    pub id: String,
    pub title: String,
    /// 확인 화면에 보일 명령(선언 그대로)과 보관함 기준 폴더
    pub command: Vec<String>,
    pub cwd: Option<String>,
    pub url: Option<String>,
    /// 실패 종류 — 문장은 렌더러 사전
    pub problem: Option<String>,
    /// 접어 둘 원문(자식 기록 끝줄 등)
    pub detail: Option<String>,
    /// 이미 떠 있어 실행 없이 탭만 연다
    pub already_running: bool,
    /// 요청부터 이 단계까지
    pub elapsed_ms: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LaunchItem {
    pub id: String,
    pub title: String,
    pub description: String,
    pub ask: Option<String>,
    /// Doki 가 켤 수 있다(`run` 선언) — 없으면 입력칸 단추를 내지 않고 AI 에 넘긴다
    pub runnable: bool,
}

/// 보관함 도구 목록(렌더러 매칭용)
pub fn list(vault: &Path) -> Vec<LaunchItem> {
    load(vault)
        .unwrap_or_default()
        .into_iter()
        .map(|l| LaunchItem {
            runnable: l.run.is_some(),
            id: l.id,
            title: l.title,
            description: l.description,
            ask: l.ask,
        })
        .collect()
}

/// 보관함에 Doki 가 켤 수 있는 도구가 하나라도 있나 — 채팅에 launch 도구를 실을지
pub fn has_runnable(vault: &Path) -> bool {
    load(vault).is_ok_and(|list| list.iter().any(|l| l.run.is_some()))
}

/// 검사 실패 종류 이름 — `Problem` 의 직렬화 이름(camelCase) 그대로
fn problem_kind(p: Problem) -> String {
    serde_json::to_value(p)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// 열 주소 — path 가 있으면 항목 주소의 출처(http://호스트:포트)에 붙인다(볼트 뷰어 앱 `/apps/<id>` 등).
/// 이 기기 http 주소가 아니면 None — 보관함 글이 탭에 바깥 주소를 열게 하지 못한다
pub fn target(base: &str, path: Option<&str>) -> Option<String> {
    if !is_local_url(base) {
        return None;
    }
    let Some(path) = path.map(str::trim).filter(|p| !p.is_empty()) else {
        return Some(base.to_string());
    };
    let safe = path.starts_with('/')
        && !path.starts_with("//")
        && !path.contains(['\\', ' '])
        && !path.chars().any(char::is_control);
    if !safe {
        return None;
    }
    let rest = base.strip_prefix("http://")?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    Some(format!("http://{host}{path}"))
}

/// 같은 보관함을 연 다른 창이 통로를 쥐고 있을 때 다시 열어 보는 간격
const REBIND_EVERY: Duration = Duration::from_secs(2);
/// 확인을 이만큼 다시 묻고도 파일이 계속 바뀌면 멈춘다
const MAX_ASKS: usize = 3;

struct Running {
    key: String,
    child: Child,
}

pub struct Launcher {
    emit: Emit,
    data_dir: PathBuf,
    trust: TrustStore,
    next: AtomicU32,
    pending: Mutex<HashMap<u32, oneshot::Sender<bool>>>,
    busy: Mutex<HashSet<String>>,
    /// 띄운 자식 — 포트를 기다리는 중인 것도 여기 있다(그 사이 앱을 끄면 함께 끈다)
    children: Mutex<Vec<Running>>,
    port_wait: Mutex<Duration>,
    /// 지금 열린 보관함의 요청 통로(doki-mcp → Doki)
    listener: Mutex<Option<(PathBuf, tauri::async_runtime::JoinHandle<()>)>>,
}

/// 진행 중 표시를 끝에 지운다(실패·거절 길 포함)
struct BusyGuard<'a> {
    set: &'a Mutex<HashSet<String>>,
    key: String,
}

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.set
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.key);
    }
}

fn path_with(dir: Option<&Path>, env: &Env) -> Env {
    let mut env = env.clone();
    let Some(dir) = dir else {
        return env;
    };
    let key = env
        .keys()
        .find(|k| k.eq_ignore_ascii_case("PATH"))
        .cloned()
        .unwrap_or_else(|| "PATH".to_string());
    let sep = if cfg!(windows) { ";" } else { ":" };
    let old = env.get(&key).cloned().unwrap_or_default();
    let front = dir.to_string_lossy();
    let joined = if old.is_empty() {
        front.into_owned()
    } else {
        format!("{front}{sep}{old}")
    };
    env.insert(key, joined);
    env
}

/// 지금 디스크의 실행 파일로 검사·지문을 다시 낸다
fn current(
    vault: &Path,
    declared: &doki_launch::Launcher,
    run: &Run,
) -> Result<(Prepared, String), String> {
    let prepared = prepare(vault, declared).map_err(problem_kind)?;
    let print = fingerprint(vault, run, &prepared).map_err(|_| "badFile".to_string())?;
    Ok((prepared, print))
}

impl Launcher {
    pub fn new(data_dir: &Path, emit: Emit) -> Self {
        Self {
            emit,
            data_dir: data_dir.to_path_buf(),
            trust: TrustStore::new(data_dir),
            next: AtomicU32::new(1),
            pending: Mutex::default(),
            busy: Mutex::default(),
            children: Mutex::default(),
            port_wait: Mutex::new(PORT_WAIT),
            listener: Mutex::default(),
        }
    }

    /// 포트 대기 상한을 바꾼다 — 시험이 timeout 길을 짧게 본다
    pub fn set_port_wait(&self, limit: Duration) {
        *self
            .port_wait
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = limit;
    }

    fn send(&self, event: LaunchEvent) {
        match serde_json::to_value(&event) {
            Ok(value) => (self.emit)(crate::events::LAUNCH_EVENT, value),
            Err(err) => crate::doki_warn!("launch event: {err}"),
        }
    }

    /// 확인 화면의 답 — 기다리는 요청이 없으면 false
    pub fn answer(&self, request_id: u32, allow: bool) -> bool {
        let sender = self
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&request_id);
        sender.is_some_and(|s| s.send(allow).is_ok())
    }

    /// 확인 화면을 띄우고 답을 기다린다 — 답이 없거나(상한) 요청한 쪽(AI)이 연결을 닫으면 거절
    async fn ask(
        &self,
        request_id: u32,
        confirm: LaunchEvent,
        abandoned: &mut Option<Closed>,
    ) -> bool {
        let (tx, rx) = oneshot::channel();
        self.pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(request_id, tx);
        self.send(confirm);
        let gone = async {
            match abandoned.as_mut() {
                Some(closed) => {
                    let _ = closed.await;
                }
                None => std::future::pending::<()>().await,
            }
        };
        let allowed = tokio::select! {
            answer = tokio::time::timeout(CONFIRM_WAIT, rx) => matches!(answer, Ok(Ok(true))),
            () = gone => false,
        };
        self.pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&request_id);
        allowed
    }

    /// 한 요청을 끝까지 — 답(Reply)은 MCP 도구가 AI 에 돌려준다. 단추 길도 실패를 이벤트로 알린다
    pub async fn open(
        &self,
        vault: &Path,
        env: &Env,
        id: &str,
        path: Option<&str>,
        origin: LaunchOrigin,
        mut abandoned: Option<Closed>,
    ) -> Reply {
        let started = Instant::now();
        let request_id = self.next.fetch_add(1, Ordering::Relaxed);
        let declared = load(vault)
            .ok()
            .and_then(|list| list.into_iter().find(|l| l.id == id));
        let event = |phase: LaunchPhase| LaunchEvent {
            request_id,
            phase,
            origin,
            id: id.to_string(),
            title: declared
                .as_ref()
                .map_or_else(|| id.to_string(), |d| d.title.clone()),
            command: declared
                .as_ref()
                .and_then(|d| d.run.as_ref())
                .map(|r| r.command.clone())
                .unwrap_or_default(),
            cwd: declared
                .as_ref()
                .and_then(|d| d.run.as_ref())
                .map(|r| r.cwd.clone()),
            url: None,
            problem: None,
            detail: None,
            already_running: false,
            elapsed_ms: u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX),
        };
        let fail = |kind: &str, detail: Option<String>| {
            self.send(LaunchEvent {
                problem: Some(kind.to_string()),
                detail,
                ..event(LaunchPhase::Failed)
            });
            Reply::failed(kind)
        };
        let Some(declared) = declared.as_ref() else {
            return fail("unknown", None);
        };
        // 탭에 여는 주소는 이 기기 http 만 — 이미 떠 있는 길도 같은 검사를 지난다
        let Some(base) = declared.target_url().filter(|u| is_local_url(u)) else {
            return fail("badUrl", None);
        };
        let Some(url) = target(base, path) else {
            return fail("badPath", path.map(str::to_string));
        };
        // 이미 떠 있으면 보관함 코드를 돌리지 않으니 묻지 않고 탭만
        if let Some(port) = declared.target_port()
            && port_open(port).await
        {
            self.send(LaunchEvent {
                url: Some(url.clone()),
                already_running: true,
                ..event(LaunchPhase::Ready)
            });
            return Reply::opened(url);
        }
        let Some(run) = declared.run.as_ref() else {
            return fail("noRun", None);
        };
        let key = format!("{}\u{0}{id}", vault.display());
        if !self
            .busy
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key.clone())
        {
            return fail("busy", None);
        }
        let _busy = BusyGuard {
            set: &self.busy,
            key: key.clone(),
        };
        let (mut prepared, mut print) = match current(vault, declared, run) {
            Ok(now) => now,
            Err(kind) => return fail(&kind, None),
        };
        let program = if Path::new(&prepared.program).is_absolute() {
            Some(prepared.program.clone())
        } else {
            resolve_program(&prepared.program, env).await
        };
        let Some(program) = program else {
            return fail("programMissing", Some(prepared.program.clone()));
        };
        // 확인은 실제로 돌릴 파일에 묶는다 — 답을 기다리는 사이 바뀌었으면(git 받기·편집) 다시 묻는다
        let mut asks = 0;
        while !self.trust.is_trusted(vault, id, &print) {
            if asks == MAX_ASKS {
                return fail("changed", None);
            }
            asks += 1;
            if !self
                .ask(request_id, event(LaunchPhase::Confirm), &mut abandoned)
                .await
            {
                self.send(event(LaunchPhase::Declined));
                return Reply::failed("declined");
            }
            let shown = print.clone();
            (prepared, print) = match current(vault, declared, run) {
                Ok(now) => now,
                Err(kind) => return fail(&kind, None),
            };
            if print == shown
                && let Err(err) = self.trust.trust(vault, id, &print)
            {
                crate::doki_warn!("launch trust write: {err}");
                break;
            }
        }
        // 보관함 안 실행 파일이면 확인 뒤 다시 낸 경로를 쓴다(답을 기다리는 사이 바뀐 링크를 따르지 않게)
        let program = if Path::new(&prepared.program).is_absolute() {
            prepared.program.clone()
        } else {
            program
        };
        self.stop_key(&key);
        let log = self.data_dir.join("launch-logs").join(format!("{id}.log"));
        let child_env = path_with(Path::new(&program).parent(), env);
        let child = match spawn(&program, &prepared.args, &prepared.cwd, &child_env, &log) {
            Ok(child) => child,
            Err(err) => return fail("spawnFailed", Some(err.to_string())),
        };
        let pid = child.id();
        // 기다리는 동안에도 앱 종료 정리가 끌 수 있게 먼저 넣는다
        self.children
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Running {
                key: key.clone(),
                child,
            });
        self.send(event(LaunchPhase::Starting));
        let limit = *self
            .port_wait
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let waited = wait_port(prepared.port, limit, || self.child_state(pid)).await;
        match waited {
            Wait::Ready => {
                self.send(LaunchEvent {
                    url: Some(url.clone()),
                    ..event(LaunchPhase::Ready)
                });
                Reply::opened(url)
            }
            Wait::Exited(code) => {
                self.forget(pid);
                let tail = log_tail(&log, LOG_TAIL_LINES);
                let code = code.map_or_else(|| "signal".to_string(), |c| c.to_string());
                fail("exited", Some(format!("exit {code}\n{tail}")))
            }
            Wait::Stopped => fail("stopped", None),
            Wait::Timeout => {
                self.stop_pid(pid);
                fail("timeout", Some(log_tail(&log, LOG_TAIL_LINES)))
            }
        }
    }

    fn child_state(&self, pid: u32) -> ChildState {
        let mut children = self.children.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(r) = children.iter_mut().find(|r| r.child.id() == pid) else {
            return ChildState::Gone;
        };
        match r.child.try_wait() {
            Ok(Some(status)) => ChildState::Exited(status.code()),
            _ => ChildState::Running,
        }
    }

    // 끝난 자식을 목록에서 뺀다(이미 거둔 상태)
    fn forget(&self, pid: u32) {
        self.children
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|r| r.child.id() != pid);
    }

    fn stop_where(&self, mut hit: impl FnMut(&Running) -> bool) {
        let mut children = self.children.lock().unwrap_or_else(PoisonError::into_inner);
        children.retain_mut(|r| {
            if !hit(r) {
                return true;
            }
            doki_engine::process::kill_tree(Some(r.child.id()));
            let _ = r.child.wait();
            false
        });
    }

    fn stop_pid(&self, pid: u32) {
        self.stop_where(|r| r.child.id() == pid);
    }

    // 같은 도구의 옛 자식(포트를 놓고 죽었거나 멎은 것)을 끝낸다
    fn stop_key(&self, key: &str) {
        self.stop_where(|r| r.key == key);
    }

    /// 띄운 도구를 모두 끈다(포트를 기다리는 것 포함) — 앱 종료 때
    pub fn stop_all(&self) {
        if let Some((_, task)) = self
            .listener
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            task.abort();
        }
        self.stop_where(|_| true);
    }

    /// 이 보관함의 요청 통로 자리
    pub fn socket_for(&self, vault: &Path) -> PathBuf {
        socket_path(&self.data_dir, vault)
    }

    /// 보관함이 열릴 때 그 보관함의 통로를 연다 — 같은 보관함이면 그대로, 다른 보관함이면 옛 통로를 닫는다
    pub fn listen(self: &Arc<Self>, vault: &Path, env: Env) {
        let socket = self.socket_for(vault);
        let mut slot = self.listener.lock().unwrap_or_else(PoisonError::into_inner);
        if slot.as_ref().is_some_and(|(p, _)| *p == socket) {
            return;
        }
        if let Some((_, old)) = slot.take() {
            old.abort();
        }
        let me = Arc::clone(self);
        let bound = dunce::canonicalize(vault).unwrap_or_else(|_| vault.to_path_buf());
        let path = socket.clone();
        let task = tauri::async_runtime::spawn(async move {
            // 같은 보관함을 연 다른 창이 이미 듣고 있으면 그 창이 받는다 — 그 창이 닫히면 이어받도록 잠시 뒤 다시 본다
            let listener = loop {
                match bind(&path) {
                    Ok(listener) => break listener,
                    Err(err) if err.kind() == std::io::ErrorKind::AddrInUse => {
                        tokio::time::sleep(REBIND_EVERY).await;
                    }
                    Err(err) => {
                        crate::doki_warn!("launch socket {}: {err}", path.display());
                        return;
                    }
                }
            };
            let handler = move |req: Request, closed: Closed| {
                let me = Arc::clone(&me);
                let bound = bound.clone();
                let env = env.clone();
                async move {
                    let asked = dunce::canonicalize(&req.vault)
                        .unwrap_or_else(|_| PathBuf::from(&req.vault));
                    if asked != bound {
                        return Reply::failed("otherVault");
                    }
                    me.open(
                        &bound,
                        &env,
                        &req.id,
                        req.path.as_deref(),
                        LaunchOrigin::Agent,
                        Some(closed),
                    )
                    .await
                }
            };
            if let Err(err) = serve(listener, handler).await {
                crate::doki_warn!("launch socket {}: {err}", path.display());
            }
        });
        *slot = Some((socket, task));
    }

    /// 채팅 세션에 싣는 보관함 도구 MCP 서버 — 보관함이 run 을 선언한 도구가 있고 앱에 doki-mcp 가 실렸을 때만.
    /// 소켓 자리를 환경 변수로 넘겨 개발 빌드·옮긴 앱에서도 같은 통로로 온다
    pub fn chat_server(&self, vault: &Path, server: Option<&Path>) -> Option<McpServer> {
        let server = server?;
        if !has_runnable(vault) {
            return None;
        }
        Some(McpServer {
            name: CHAT_SERVER_NAME.to_string(),
            enabled: true,
            kind: McpKind::Stdio,
            command: server.to_string_lossy().into_owned(),
            args: vec!["--vault".into(), vault.to_string_lossy().into_owned()],
            env: [(
                SOCKET_ENV.to_string(),
                self.socket_for(vault).to_string_lossy().into_owned(),
            )]
            .into_iter()
            .collect(),
            url: String::new(),
        })
    }

    /// 띄운 도구의 프로세스 번호(시험이 종료 정리를 본다)
    pub fn running_pids(&self) -> Vec<u32> {
        self.children
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|r| r.child.id())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::target;

    #[test]
    fn target_keeps_tabs_on_this_machine() {
        let base = "http://127.0.0.1:8778/";
        assert_eq!(target(base, None).as_deref(), Some(base));
        assert_eq!(
            target(base, Some("/apps/workbench")).as_deref(),
            Some("http://127.0.0.1:8778/apps/workbench")
        );
        assert_eq!(
            target("http://localhost:8787/#single", Some("/v/a.md?x=1#h")).as_deref(),
            Some("http://localhost:8787/v/a.md?x=1#h")
        );
        for bad in [
            "//evil.com/x",
            "apps",
            "/a b",
            "/a\\b",
            "/a\u{7}",
            "javascript:alert(1)",
        ] {
            assert_eq!(target(base, Some(bad)), None, "{bad:?}");
        }
        for base in [
            "https://evil.example/",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "http://127.0.0.1@evil.com/",
        ] {
            assert_eq!(target(base, None), None, "{base}");
        }
    }
}
