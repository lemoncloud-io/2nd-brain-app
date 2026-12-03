//! 볼트 재귀 감시 — 디바운스로 변경 경로를 묶어 알린다(Electron 판 `vault-watcher.ts`).
//! `.git`·`.locks` 변경은 무시하되 `.git/logs/HEAD`(커밋·병합·체크아웃의 유일한 흔적)는 빈 묶음 = "전부 다시 보라".
//! hold 중에는 적립만 하고 `release` 에 한 번 보낸다 — 위키화가 파일을 수십 번 쓰는 동안 트리가 깜빡이지 않게.
//! ui-hangul-ignore: 개발자 주석

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

/// 묶을 변경이 없어도 이만큼마다 깨어 볼트 폴더가 남았는지 본다 — Windows 는 감시하던 폴더 자체가 지워져도 알리지 않는다
const ROOT_POLL: Duration = Duration::from_secs(1);

pub struct WatchOpts {
    pub debounce: Duration,
    /// 바뀐 볼트 상대경로 묶음 — 빈 묶음은 "전부 다시 보라"
    pub on_change: Box<dyn Fn(Vec<String>) + Send>,
    /// 볼트 폴더가 사라졌거나 감시가 죽었다 — 한 번만
    pub on_error: Box<dyn Fn() + Send>,
    pub is_held: Box<dyn Fn() -> bool + Send>,
}

enum Msg {
    Path(PathBuf),
    Error,
    /// 감시를 걸지도 못했다 — 폴더가 있어도 끝낸다
    Fatal,
    Release,
    Stop,
}

pub struct VaultWatcher {
    tx: Sender<Msg>,
    /// 감시 스레드가 살아 있나 — 폴더가 사라져 멈췄으면 같은 폴더를 다시 열 때 새로 건다
    alive: Arc<AtomicBool>,
    // 놓으면 OS 감시가 멈춘다
    _watcher: Option<RecommendedWatcher>,
}

impl VaultWatcher {
    /// hold 가 풀렸을 때 적립한 변경을 바로 보낸다
    pub fn release(&self) {
        let _ = self.tx.send(Msg::Release);
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }
}

impl Drop for VaultWatcher {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Stop);
    }
}

enum Class {
    Ignored,
    Commit,
    File(String),
}

fn classify(root: &Path, abs: &Path) -> Option<Class> {
    let rel = abs.strip_prefix(root).ok()?;
    let parts: Vec<String> = rel
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    if parts.is_empty() {
        return None;
    }
    if parts.iter().any(|p| p == ".git" || p == ".locks") {
        let commit =
            parts.len() == 3 && parts[0] == ".git" && parts[1] == "logs" && parts[2] == "HEAD";
        return Some(if commit {
            Class::Commit
        } else {
            Class::Ignored
        });
    }
    Some(Class::File(parts.join("/")))
}

/// 감시를 시작한다. 이미 없는 폴더면 `on_error` 를 부르고 아무것도 보지 않는 감시를 돌려준다
pub fn watch_vault(dir: &Path, opts: WatchOpts) -> VaultWatcher {
    let (tx, rx) = mpsc::channel::<Msg>();
    // FSEvents 는 실제 경로(/private/var/…)로 알린다 — 두 표기 모두 벗길 수 있게
    let roots: Vec<PathBuf> = {
        let mut roots = vec![dir.to_path_buf()];
        if let Ok(real) = dir.canonicalize()
            && real != dir
        {
            roots.push(real);
        }
        roots
    };
    let root = dir.to_path_buf();
    let events = tx.clone();
    let watcher =
        notify::recommended_watcher(move |res: notify::Result<notify::Event>| match res {
            Ok(event) => {
                if matches!(event.kind, EventKind::Access(_)) {
                    return;
                }
                for path in event.paths {
                    let _ = events.send(Msg::Path(path));
                }
            }
            Err(_) => {
                let _ = events.send(Msg::Error);
            }
        })
        .and_then(|mut w| w.watch(dir, RecursiveMode::Recursive).map(|()| w));
    let watcher = match watcher {
        Ok(w) => Some(w),
        Err(err) => {
            eprintln!("[doki-vault] could not watch {}: {err}", dir.display());
            let _ = tx.send(Msg::Fatal);
            None
        }
    };

    let alive = Arc::new(AtomicBool::new(true));
    let alive_in_thread = alive.clone();
    let root_for_errors = dir.to_path_buf();
    thread::spawn(move || {
        // 어느 길로 끝나든 죽었다고 남긴다
        struct Dead(Arc<AtomicBool>);
        impl Drop for Dead {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }
        let mark_dead = alive_in_thread.clone();
        let _dead = Dead(alive_in_thread);
        let WatchOpts {
            debounce,
            on_change,
            on_error,
            is_held,
        } = opts;
        let mut pending: BTreeSet<String> = BTreeSet::new();
        let mut committed = false;
        let mut armed = false;
        // 알리기 전에 죽었다고 남긴다 — 알림을 받고 곧장 다시 열면 새 감시를 건다
        let fail = |on_error: &dyn Fn()| {
            mark_dead.store(false, Ordering::SeqCst);
            on_error();
        };
        loop {
            let msg = rx.recv_timeout(if armed { debounce } else { ROOT_POLL });
            match msg {
                Ok(Msg::Path(path)) => {
                    // 루트 자체가 사라졌다 — 이동·삭제
                    if !root.exists() {
                        fail(&*on_error);
                        return;
                    }
                    let class = roots.iter().find_map(|r| classify(r, &path));
                    match class {
                        Some(Class::File(rel)) => {
                            pending.insert(rel);
                            armed = true;
                        }
                        Some(Class::Commit) => {
                            committed = true;
                            armed = true;
                        }
                        Some(Class::Ignored) | None => {}
                    }
                }
                // 감시 오류 — 폴더가 사라졌을 때만 끝낸다. 하위 폴더 권한 같은 일시 오류로 감시를 영영 잃지 않게
                Ok(Msg::Error) => {
                    if root_for_errors.exists() {
                        eprintln!(
                            "[doki-vault] watch error under {}, still watching",
                            root_for_errors.display()
                        );
                        continue;
                    }
                    fail(&*on_error);
                    return;
                }
                Ok(Msg::Fatal) => {
                    fail(&*on_error);
                    return;
                }
                Ok(Msg::Release) | Err(RecvTimeoutError::Timeout) => {
                    // 하위 파일이 지워지는 알림만 오고 루트가 사라진 알림은 없을 수 있다(Windows) — 보내기 전에 루트를 본다
                    if !root.exists() {
                        fail(&*on_error);
                        return;
                    }
                    if pending.is_empty() && !committed {
                        armed = false;
                        continue;
                    }
                    // hold 중 — 적립해 둔 채 주기적으로 다시 본다(활동이 끝나면 보낸다)
                    if is_held() {
                        armed = true;
                        continue;
                    }
                    // 커밋은 어느 파일이 달라 보이는지 말해 주지 않는다 — 빈 묶음은 "전부 다시 보라"
                    let rels = if committed {
                        Vec::new()
                    } else {
                        std::mem::take(&mut pending).into_iter().collect()
                    };
                    pending.clear();
                    committed = false;
                    armed = false;
                    on_change(rels);
                }
                Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });

    VaultWatcher {
        tx,
        alive,
        _watcher: watcher,
    }
}
